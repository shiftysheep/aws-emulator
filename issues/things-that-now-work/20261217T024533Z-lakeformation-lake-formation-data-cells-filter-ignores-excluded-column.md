Issue-Source: trace-sweep-divergence
Issue-Trace: data-cells-filter-excluded-column-character-range
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: data-cells-filter-excluded-column-character-range
Issue-Shape-Id: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Key: lakeformation|CreateDataCellsFilter|4xx->2xx|$
Issue-Key: lakeformation|CreateDataCellsFilter|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lakeformation|CreateDataCellsFilter|4xx->2xx|status
Issue-Key: lakeformation|CreateDataCellsFilter|4xx->4xx|$.Message
Issue-Key: lakeformation|CreateDataCellsFilter|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lakeformation|GetDataCellsFilter|4xx->2xx|$.Message
Issue-Key: lakeformation|GetDataCellsFilter|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lakeformation|GetDataCellsFilter|4xx->2xx|status
Issue-Key: lakeformation|CreateDataCellsFilter|2xx->4xx|$
Issue-Key: lakeformation|CreateDataCellsFilter|2xx->4xx|status
Issue-Key: lakeformation|GetDataCellsFilter|2xx->2xx|$.DataCellsFilter.ColumnNames
Issue-Key: lakeformation|GetDataCellsFilter|2xx->2xx|$.DataCellsFilter.ColumnWildcard.ExcludedColumnNames[*]
Issue-Finder-Service: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Trace-Services: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# Lake Formation data cells filter ignores excluded column validation and misreports stored state

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataCellsFilter

## Description
Five causes on the Lake Formation data-cells-filter path, all observed in one fixture. The first cause (an unvalidated ColumnWildcard.ExcludedColumnNames entry) makes the emulator store a filter AWS refuses; causes 2-4 are the follow-on state divergences that wrong store produces, and cause 5 is a serializer defect in the read-back. Each must be closed and re-replayed separately: closing cause 1 alone does not make steps task#4-task#7 agree, because the AlreadyExists/EntityNotFound sequencing and the ColumnNames serialization are separate code paths.

Cause 1 of 5 - CreateDataCellsFilter accepts an excluded column name the table does not have. AWS: the filter in TableData is validated against the named Glue table's current schema; an ExcludedColumnNames entry naming a column that does not exist on the table is refused with HTTP 400 InvalidInputException and the message "One or more columns in the exclude columns list does not exist." (Smithy: CreateDataCellsFilter input TableData -> DataCellsFilter, ColumnWildcard.ExcludedColumnNames -> ColumnNames; modeled error InvalidInputException, httpError 400, member Message. The column name in this fixture carries a character outside ColumnNames' element pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$ - a 0x01 control byte - so it can never name a real column.) The message is entirely fixed text with no variable parts. Emulator: answers HTTP 200 with an empty body and stores the filter, and emits no x-amzn-errortype header. Why: a client gets a data-cells filter AWS would have rejected, so the row/column protection it believes it configured is undefined, and its negative test for a bad exclude list passes where AWS fails it. Fix: schema validation of ColumnNames/ColumnWildcard.ExcludedColumnNames in the CreateDataCellsFilter handler's input validation. Note: the open behavioral issue "Lake Formation grants are not enforced in Glue SearchTables and data-cells filters are accepted against columns the table does not have" (20261216T225108Z-glue-lakeformation-...) describes the same family from the behavioral corpus but carries no wire replay key for this step. Traces: data-cells-filter-excluded-column-character-range#task#3.

Cause 2 of 5 - the second create of the same bad filter reports the wrong error class. AWS: because the first create was refused, nothing exists, so a repeat of the same invalid request is refused for the SAME reason - HTTP 400, error type InvalidInputException, message "One or more columns in the exclude columns list does not exist." Emulator: HTTP 400 with x-amzn-errortype AlreadyExistsException and Message "Data cells filter already exists.", i.e. it reports the filter it should never have stored. Why: a client retrying a rejected create is told the name is taken rather than that its exclude list is invalid, and cannot distinguish a validation fault from a collision. Fix: the CreateDataCellsFilter handler must validate before the existence check, so validation errors are not masked by AlreadyExistsException. Traces: data-cells-filter-excluded-column-character-range#task#4.

Cause 3 of 5 - GetDataCellsFilter returns a filter that should not exist. AWS: a Get for a filter whose create was refused answers HTTP 400 EntityNotFoundException with Message "Entity Not Found" (Smithy: GetDataCellsFilter errors include EntityNotFoundException, httpError 400, member Message). The message is fixed text. Emulator: HTTP 200 carrying the DataCellsFilter it wrongly stored, with no Message and no x-amzn-errortype. Why: a client probing whether its rejected filter exists is told it does, so cleanup and idempotency logic takes the wrong branch. Fix: GetDataCellsFilter state lookup plus the EntityNotFoundException path in its handler. Traces: data-cells-filter-excluded-column-character-range#task#5.

Cause 4 of 5 - the corrected create is refused as a duplicate. AWS: after the invalid creates were refused, creating the filter with a valid exclude list succeeds with HTTP 200 and an empty body. Emulator: HTTP 400 with Message "Data cells filter already exists." Why: the legitimate create - the only one AWS accepts - is the one the emulator rejects, so a client that sanitizes its input and retries can never create the filter. Fix: same handler ordering as cause 1; once invalid creates leave no state, the valid create must succeed. Traces: data-cells-filter-excluded-column-character-range#task#6.

Cause 5 of 5 - GetDataCellsFilter omits the empty ColumnNames list. AWS: the returned DataCellsFilter carries ColumnNames as an empty list when the filter was created with a ColumnWildcard rather than an explicit column list (Smithy: DataCellsFilter.ColumnNames -> ColumnNames, a non-sparse list, not marked required). Emulator: omits ColumnNames entirely (null), and - as a consequence of cause 1 - returns the unsanitized excluded column name still carrying the control byte instead of the name from the accepted create. Why: a client that reads response["DataCellsFilter"]["ColumnNames"] gets a KeyError/None where AWS gives an empty list, and sees a column name AWS never stored. Fix: the GetDataCellsFilter serializer for DataCellsFilter (emit the empty list rather than eliding it). Traces: data-cells-filter-excluded-column-character-range#task#7.

## Evidence
Cause 1 (task#3): expected status 400 with body {'Message': 'One or more columns in the exclude columns list does not exist.'} and an x-amzn-errortype header; got status 200, body {}, no errortype header.
Cause 2 (task#4): status 400 on both sides; $.Message expected 'One or more columns in the exclude columns list does not exist.', got 'Data cells filter already exists.'; $headers.x-amzn-errortype got 'AlreadyExistsException'.
Cause 3 (task#5): expected 400 with $.Message 'Entity Not Found' and an errortype header; got 200 with no Message and no errortype header.
Cause 4 (task#6): expected 200 with body {}; got 400 with {'Message': 'Data cells filter already exists.'}.
Cause 5 (task#7): $.DataCellsFilter.ColumnNames expected [], got None; $.DataCellsFilter.ColumnWildcard.ExcludedColumnNames[0] expected 'card_number', got 'card_number\x01'.

## Steps to Reproduce
Replay fixture data-cells-filter-excluded-column-character-range (steps task#3 through task#7). Minimal repro: against an existing Glue table, call lakeformation.create_data_cells_filter(TableData={...,'ColumnWildcard':{'ExcludedColumnNames':['card_number\x01']}}) - AWS answers 400 InvalidInputException 'One or more columns in the exclude columns list does not exist.', the emulator answers 200. Then repeat the call (AWS: same 400; emulator: 400 AlreadyExistsException), get_data_cells_filter for that name (AWS: 400 'Entity Not Found'; emulator: 200 with the filter), create it again with the clean name 'card_number' (AWS: 200; emulator: 400 already exists) and get it (AWS: ColumnNames [] and the clean excluded name; emulator: ColumnNames absent and the control byte retained).
