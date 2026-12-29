Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__lakeformation.crawler-table-prefix-over-128-bytes-rejected-and-128-names-the-crawled-table glue__lakeformation.create-crawler-with-lake-formation-credentials-rejected-without-data-location-permission glue__lakeformation.create-data-cells-filter-row-expression-on-unknown-column-rejected glue__lakeformation.update-data-cells-filter-with-stale-version-id-rejected
Issue-Key: glue__lakeformation.crawler-table-prefix-over-128-bytes-rejected-and-128-names-the-crawled-table|run#44|AssertionError|assert names == [expected], (
Issue-Key: glue__lakeformation.create-crawler-with-lake-formation-credentials-rejected-without-data-location-permission|run#30|AssertionError|assert (code == "InvalidInputException" and message.startswith(head)
Issue-Key: glue__lakeformation.create-data-cells-filter-row-expression-on-unknown-column-rejected|run#15|AssertionError|assert got == ("InvalidInputException",
Issue-Key: glue__lakeformation.update-data-cells-filter-with-stale-version-id-rejected|run#22|AssertionError|assert got == ("ConcurrentModificationException", _STALE), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 48afc4ef46e72fbc4a97164c08eb596420982905

# Lake Formation / Glue crawl surface: a crawl registers no tables and three refusals carry emulator wording (4 causes)

> _Note: this issue was identified against the code base at commit `48afc4ef46e72fbc4a97164c08eb596420982905`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataCellsFilter

## Description
REOPENS 20261216T225108Z-glue-lakeformation-lake-formation-grants-are-not-enforced-in-glue.md: its fix left the call refused. That resolved issue named all four checks below; the three validation paths now DO refuse, but each refuses with emulator-authored wording instead of the sentence the recording pins, and its Cause 4 (a crawl that registers no table) is unchanged. These are therefore not described as new defects — they are what that fix left behind.

Cause 1 of 4: a crawl that reports SUCCEEDED registers no catalog table at all. Failing check id: glue__lakeformation.crawler-table-prefix-over-128-bytes-rejected-and-128-names-the-crawled-table.
AWS: recorded behavior only — a crawler with an S3 target and a TablePrefix, run to LastCrawl.Status SUCCEEDED, registers exactly one table in its DatabaseName whose Name is the prefix concatenated with the crawled folder, cut to the 128-character TablePrefix bound with the tail replaced by '...', and whose StorageDescriptor.Columns are inferred from the crawled objects (here [('sku','string'), ('qty','bigint')]). Lake Formation then holds an ALL grant on that table for the crawler role that created it and no IAM_ALLOWED_PRINCIPALS grant.
Emulator: the TablePrefix validation and read-back assertions pass and the crawl reaches LastCrawl.Status SUCCEEDED, but GetTables over the database returns an empty TableList, so no table, no inferred schema and no Lake Formation grant exist.
Why: a client that crawls a location and then reads the catalog gets an empty database after a crawl that reported no error; every downstream read (Athena, a Glue job, a Lake Formation grant on the crawled table) has nothing to bind to, and the crawler's naming and prefix-truncation contract can never be observed.
Fix: the crawler run's table-registration step (the crawl must write the inferred table into the catalog under the prefix-derived name) and the Lake Formation grant it creates for the crawler role.
Traces: glue__lakeformation.crawler-table-prefix-over-128-bytes-rejected-and-128-names-the-crawled-table.

Cause 2 of 4: CreateCrawler with Lake Formation credentials and no data-location grant is refused with the right code but the wrong sentence. Failing check id: glue__lakeformation.create-crawler-with-lake-formation-credentials-rejected-without-data-location-permission.
AWS: recorded behavior only — the refusal is HTTP 400 InvalidInputException whose Message BEGINS 'Insufficient Lake Formation permission(s) on s3://<bucket>/<prefix>/.' and ENDS ' in the AWS Glue User Guide.' The fixed text is that opening clause and the closing guide pointer; the only variable part is the S3 location from the crawler's S3Targets[].Path, which the sentence reproduces as given.
Emulator: HTTP 400 InvalidInputException (code correct) with Message 'Insufficient Lake Formation permission(s): Required Data Location Access on s3://<bucket>/<prefix>/' — a different sentence that neither opens with AWS's clause nor closes with the guide pointer.
Why: a client branching on, logging or asserting this refusal sees text AWS never sends, and an operator loses the documentation pointer AWS attaches to it. The same wording is served for the UpdateCrawler-to-Lake-Formation-credentials path the check exercises next.
Fix: the CreateCrawler/UpdateCrawler handler's Lake Formation data-location precondition refusal (message formatting only; the InvalidInputException class and 400 status are correct).
Traces: glue__lakeformation.create-crawler-with-lake-formation-credentials-rejected-without-data-location-permission.

Cause 3 of 4: CreateDataCellsFilter with a RowFilter naming a column the table lacks is refused with emulator wording. Failing check id: glue__lakeformation.create-data-cells-filter-row-expression-on-unknown-column-rejected.
AWS: Smithy (services/service-com-amazonaws-lakeformation-awslakeformation/smithy-model/com-amazonaws-lakeformation-awslakeformation.json) binds CreateDataCellsFilter (TableData @required, POST /CreateDataCellsFilter) with InvalidInputException (client, HTTP 400) among its errors. Recorded behavior: the refusal Message is 'Column <name> is neither partition or table columns.' — fixed text 'Column ' and ' is neither partition or table columns.' around one variable part, the offending column name taken from the RowFilter.FilterExpression. A predicate on either a StorageDescriptor column or a PartitionKey is accepted and reads back verbatim (both of those assertions pass).
Emulator: HTTP 400 InvalidInputException (code correct) with Message 'One or more columns in the row filter does not exist.' — different fixed text, and it names no column.
Why: the caller cannot tell WHICH column of a multi-predicate expression was rejected, so an authoring client cannot point its user at the bad identifier, and code matching AWS's sentence never matches.
Fix: the CreateDataCellsFilter handler's row-filter column validation (message formatting; it must carry the rejected column name).
Traces: glue__lakeformation.create-data-cells-filter-row-expression-on-unknown-column-rejected.

Cause 4 of 4: UpdateDataCellsFilter with a superseded VersionId is refused with emulator wording. Failing check id: glue__lakeformation.update-data-cells-filter-with-stale-version-id-rejected.
AWS: Smithy binds UpdateDataCellsFilter (TableData @required, POST /UpdateDataCellsFilter) with ConcurrentModificationException (client, HTTP 400) among its errors. Recorded behavior: the refusal Message is exactly 'Update to cell filter failed due to a concurrent modification. Version id in the request may not be up-to-date.' — entirely fixed text with no variable part; neither the stale version id nor the filter name appears in it.
Emulator: HTTP 400 ConcurrentModificationException (code correct) with Message 'Stale version id provided.'
Why: a client that retries on AWS's optimistic-concurrency sentence (the only textual signal this error class carries) does not recognise the emulator's, so a stale-write retry loop either never triggers or is coded against text AWS never sends.
Fix: the UpdateDataCellsFilter handler's VersionId check refusal (message formatting; the ConcurrentModificationException class and 400 status are correct).
Traces: glue__lakeformation.update-data-cells-filter-with-stale-version-id-rejected.

## Evidence
Cause 1: glue__lakeformation.crawler-table-prefix-over-128-bytes-rejected-and-128-names-the-crawled-table (mismatch) — AssertionError "the crawl created tables [] (length, from 100), expected one of 128 characters ending 'abcdefghijabcdefghijabcde...'". The 129-byte TablePrefix refusal (ValidationException, '1 validation error detected: Value ... at 'tablePrefix' failed to satisfy constraint: Member must have length less than or equal to 128'), the 128-byte read-back and LastCrawl.Status == 'SUCCEEDED' all passed; only the registered table is missing.

Cause 2: glue__lakeformation.create-crawler-with-lake-formation-credentials-rejected-without-data-location-permission (mismatch) — AssertionError "CreateCrawler with Lake Formation credentials answered 'InvalidInputException': 'Insufficient Lake Formation permission(s): Required Data Location Access on s3://<bucket>/tickets/'". Expected a Message beginning 'Insufficient Lake Formation permission(s) on s3://<bucket>/tickets/.' and ending ' in the AWS Glue User Guide.' The bucket name in the recording is this run's generated name; the requirement is the sentence's fixed clauses around the crawler's own S3 target path.

Cause 3: glue__lakeformation.create-data-cells-filter-row-expression-on-unknown-column-rejected (mismatch) — AssertionError "a row filter on a column the table lacks answered ('InvalidInputException', 'One or more columns in the row filter does not exist.')". Expected ('InvalidInputException', 'Column <column> is neither partition or table columns.') for the column named in the rejected FilterExpression (the check's table has columns sensor/celsius and partition key day; the predicate names a column the table lacks).

Cause 4: glue__lakeformation.update-data-cells-filter-with-stale-version-id-rejected (mismatch) — AssertionError "an update carrying superseded version '1' answered ('ConcurrentModificationException', 'Stale version id provided.')". Expected ('ConcurrentModificationException', 'Update to cell filter failed due to a concurrent modification. Version id in the request may not be up-to-date.'). The version number '1' is this run's value and is not part of the message.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral checks listed in trace_ids.
2. Cause 1: create a bucket with one CSV under <bucket>/landing/stock/, a Glue database, a Glue-assumable role granted CREATE_TABLE/DESCRIBE in Lake Formation, then glue.create_crawler(...Targets={'S3Targets':[{'Path':'s3://<bucket>/landing/stock/'}]}), glue.update_crawler(Name=..., TablePrefix=<128 chars>), glue.start_crawler, poll to LastCrawl.Status SUCCEEDED, then paginate glue.get_tables(DatabaseName=<db>) — the TableList is empty instead of holding the one prefix-named table.
3. Cause 2: glue.create_crawler(..., LakeFormationConfiguration={'UseLakeFormationCredentials': True}) with no DATA_LOCATION_ACCESS grant on the target path and read Error.Message.
4. Cause 3: create a Glue table with columns sensor/celsius and partition key day, then lakeformation.create_data_cells_filter(TableData={..., 'ColumnWildcard': {}, 'RowFilter': {'FilterExpression': 'humidity > 80'}}) and read Error.Message.
5. Cause 4: create a data cells filter, update it once to bump its VersionId, then call lakeformation.update_data_cells_filter with the superseded VersionId and read Error.Message.
