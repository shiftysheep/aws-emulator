Issue-Source: trace-sweep-divergence
Issue-Trace: dms-catalog-describe-endpoint-settings
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-catalog-describe-endpoint-settings
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AfterConnectScript"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AfterConnectScript"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthenticationMethod"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthenticationMethod"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CleanSourceMetadataOnMismatch"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CleanSourceMetadataOnMismatch"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EventsPollInterval"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EventsPollInterval"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EventsPollInterval"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EventsPollInterval"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EventsPollInterval"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExecuteTimeout"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExecuteTimeout"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxFileSize"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxFileSize"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelLoadThreads"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelLoadThreads"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelLoadThreads"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelLoadThreads"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelLoadThreads"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServerTimezone"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServerTimezone"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TargetDbType"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TargetDbType"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BabelfishDatabaseName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BabelfishDatabaseName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CaptureDdls"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CaptureDdls"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatabaseMode"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatabaseMode"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DdlArtifactsSchema"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DdlArtifactsSchema"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DdlArtifactsSchema"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DisableUnicodeSourceFilter"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DisableUnicodeSourceFilter"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FailTasksOnLobTruncation"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FailTasksOnLobTruncation"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FailTasksOnLobTruncation"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatEnable"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatEnable"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatFrequency"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatFrequency"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatFrequency"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatSchema"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatSchema"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapBooleanAsBoolean"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapBooleanAsBoolean"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapBooleanAsBoolean"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapJsonbAsClob"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapJsonbAsClob"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapJsonbAsClob"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapLongVarcharAs"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapLongVarcharAs"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapLongVarcharAs"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="PluginName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="PluginName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SlotName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SlotName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TrimSpaceInChar"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TrimSpaceInChar"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AcceptAnyDate"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AcceptAnyDate"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BucketFolder"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BucketFolder"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CaseSensitiveNames"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CaseSensitiveNames"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CompUpdate"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CompUpdate"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ConnectionTimeout"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ConnectionTimeout"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DateFormat"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DateFormat"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EmptyAsNull"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EmptyAsNull"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EncryptionMode"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EncryptionMode"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExplicitIds"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExplicitIds"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FileTransferUploadStreams"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FileTransferUploadStreams"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FileTransferUploadStreams"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FileTransferUploadStreams"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="LoadTimeout"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="LoadTimeout"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RemoveQuotes"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RemoveQuotes"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplaceChars"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplaceChars"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplaceInvalidChars"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplaceInvalidChars"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServerSideEncryptionKmsKeyId"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServerSideEncryptionKmsKeyId"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TimeFormat"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TimeFormat"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TrimBlanks"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TrimBlanks"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TruncateColumns"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TruncateColumns"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="WriteBufferSize"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="WriteBufferSize"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddColumnName"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddColumnName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddColumnName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddTrailingPaddingCharacter"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddTrailingPaddingCharacter"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CannedAclForObjects"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CannedAclForObjects"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CannedAclForObjects"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcInsertsAndUpdates"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcInsertsOnly"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcInsertsOnly"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcMaxBatchInterval"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcMaxBatchInterval"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcMaxBatchInterval"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcMinFileSize"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcMinFileSize"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcMinFileSize"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcPath"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcPath"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CompressionType"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CompressionType"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CompressionType"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvDelimiter"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvDelimiter"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvDelimiter"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvNoSupValue"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvNoSupValue"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvNoSupValue"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvNullValue"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvNullValue"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvNullValue"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvRowDelimiter"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvRowDelimiter"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CsvRowDelimiter"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DataFormat"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DataFormat"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DataPageSize"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DataPageSize"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DataPageSize"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionDelimiter"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionDelimiter"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionDelimiter"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionEnabled"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionEnabled"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionEnabled"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionEnabled"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionSequence"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionSequence"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionSequence"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionTimezone"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatePartitionTimezone"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DictPageSizeLimit"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DictPageSizeLimit"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DictPageSizeLimit"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableStatistics"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableStatistics"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableStatistics"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EncodingType"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EncodingType"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EncodingType"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExpectedBucketOwner"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExpectedBucketOwner"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExternalTableDefinition"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExternalTableDefinition"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="GlueCatalogGeneration"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="GlueCatalogGeneration"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="GlueCatalogGeneration"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IgnoreHeaderRows"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IgnoreHeaderRows"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IgnoreHeaderRows"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeOpForFullLoad"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeOpForFullLoad"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParquetTimestampInMillisecond"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParquetTimestampInMillisecond"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParquetTimestampInMillisecond"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParquetVersion"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParquetVersion"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParquetVersion"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="PreserveTransactions"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="PreserveTransactions"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Rfc4180"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Rfc4180"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RowGroupLength"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RowGroupLength"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RowGroupLength"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TimestampColumnName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TimestampColumnName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseCsvNoSupValue"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseCsvNoSupValue"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseCsvNoSupValue"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseTaskStartTimeForFullLoadTimestamp"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseTaskStartTimeForFullLoadTimestamp"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxFileSize"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelLoadThreads"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TargetDbType"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CurrentLsn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CurrentLsn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="KeepCsvFiles"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="KeepCsvFiles"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxKBytesPerRead"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxKBytesPerRead"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxKBytesPerRead"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SetDataCaptureChanges"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SetDataCaptureChanges"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BcpPacketSize"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BcpPacketSize"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BcpPacketSize"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BcpPacketSize"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BcpPacketSize"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ControlTablesFileGroup"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ControlTablesFileGroup"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ForceLobLookup"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ForceLobLookup"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="QuerySingleAlwaysOnNode"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="QuerySingleAlwaysOnNode"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadBackupOnly"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadBackupOnly"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SafeguardPolicy"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SafeguardPolicy"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TlogAccessMode"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TlogAccessMode"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseBcpFullLoad"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseBcpFullLoad"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseBcpFullLoad"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseThirdPartyBackupDevice"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseThirdPartyBackupDevice"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ForceLobLookup"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SafeguardPolicy"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TlogAccessMode"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AccessAlternateDirectly"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AccessAlternateDirectly"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddSupplementalLogging"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddSupplementalLogging"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AddSupplementalLogging"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AdditionalArchivedLogDestId"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AdditionalArchivedLogDestId"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AdditionalArchivedLogDestId"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AllowSelectNestedTables"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AllowSelectNestedTables"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AllowSelectNestedTables"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogDestId"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogDestId"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogDestId"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogDestId"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogDestId"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogsOnly"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogsOnly"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ArchivedLogsOnly"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AsmPassword"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AsmServer"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AsmServer"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AsmUser"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AsmUser"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CharLengthSemantics"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CharLengthSemantics"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CharLengthSemantics"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ConvertTimestampWithZoneToUTC"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ConvertTimestampWithZoneToUTC"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ConvertTimestampWithZoneToUTC"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DirectPathNoLog"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DirectPathNoLog"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DirectPathParallelLoad"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DirectPathParallelLoad"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableHomogenousTablespace"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableHomogenousTablespace"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableHomogenousTablespace"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExtraArchivedLogDestIds"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExtraArchivedLogDestIds"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="NumberDatatypeScale"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="NumberDatatypeScale"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="NumberDatatypeScale"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="OpenTransactionWindow"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="OpenTransactionWindow"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="OpenTransactionWindow"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="OpenTransactionWindow"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="OpenTransactionWindow"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="OraclePathPrefix"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="OraclePathPrefix"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelAsmReadThreads"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelAsmReadThreads"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelAsmReadThreads"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelAsmReadThreads"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ParallelAsmReadThreads"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadAheadBlocks"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadAheadBlocks"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadAheadBlocks"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadTableSpaceName"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadTableSpaceName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadTableSpaceName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplacePathPrefix"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplacePathPrefix"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RetryInterval"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RetryInterval"].IntValueMax
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RetryInterval"].IntValueMin
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RetryInterval"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RetryInterval"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="RetryInterval"].Units
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerOracleAsmAccessRoleArn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerOracleAsmAccessRoleArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerOracleAsmSecretId"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerOracleAsmSecretId"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecurityDbEncryption"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecurityDbEncryptionName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecurityDbEncryptionName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SpatialDataOptionToGeoJsonFunctionName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SpatialDataOptionToGeoJsonFunctionName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="StandbyDelayTime"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="StandbyDelayTime"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="StandbyDelayTime"].Units
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseAlternateFolderForOnline"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseAlternateFolderForOnline"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseBFile"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseBFile"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseBFile"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseDirectPathFullLoad"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseDirectPathFullLoad"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseDirectPathFullLoad"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseLogminerReader"].Applicability
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseLogminerReader"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseLogminerReader"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UsePathPrefix"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UsePathPrefix"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthMechanism"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthMechanism"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthMechanism"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthSource"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthSource"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthType"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthType"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthType"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplicateShardCollections"].Applicability
Issue-Related: 20261224T210906Z-dms-describeendpointsettings-catalog-omits-sensitive-and-serverlessobject-on.md
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 934a43402fcef52743f94ba598e561a0f3d2aebc

# dms DescribeEndpointSettings reports Applicability BOTH and drops numeric bounds

> _Note: this issue was identified against the code base at commit `934a43402fcef52743f94ba598e561a0f3d2aebc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpointSettings

## Description
THIS ISSUE BUNDLES 10 SEPARATE CAUSES. Each cause is one engine's endpoint-setting catalog as DescribeEndpointSettings publishes it, and each must be closed before this issue is submitted.

Shared fault: where AWS constrains a setting -- an Applicability of SOURCE_ONLY or TARGET_ONLY, an integer range (IntValueMin/IntValueMax), a unit of measure (Units) or a DefaultValue -- the emulator either reports the constant Applicability 'BOTH' (or the wrong one of SOURCE_ONLY/TARGET_ONLY) or omits the constraint member entirely. Status is 200 on both sides for every cause, so no error code or message is at issue; the divergence is the content of the 200 body.

General AWS reference used for all ten causes -- Smithy (services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model): EndpointSetting declares Applicability (String, "The relevance or validity of an endpoint setting for an engine name and its endpoint type"), IntValueMin ("The minimum value of an endpoint setting that is of type int"), IntValueMax ("The maximum value of an endpoint setting that is of type int"), Units ("The unit of measure for this endpoint setting"), DefaultValue ("The default value of the endpoint setting if no value is specified using CreateEndpoint or ModifyEndpoint"), plus Sensitive. The concrete per-setting values are recorded behavior only -- the model names the members, the recording supplies the engine-specific values. Each cause below also shows the missing Sensitive/ServerlessObject members tracked by the companion bundle "dms DescribeEndpointSettings catalog omits Sensitive and ServerlessObject on every setting"; closing this issue means getting the constraint members right.

---
Cause 1 of 10: the catalog with EventsPollInterval/MaxFileSize/ParallelLoadThreads/TargetDbType/ServerTimezone.
AWS: 200; EventsPollInterval has Applicability SOURCE_ONLY with IntValueMin 1 and IntValueMax 60; MaxFileSize has IntValueMin 1 and IntValueMax 100000000; ParallelLoadThreads has DefaultValue '1' with IntValueMin 1 and IntValueMax 5.
Emulator: 200, but EventsPollInterval.Applicability is 'BOTH', and IntValueMin/IntValueMax/DefaultValue are absent on all of those settings.
Why: a client that validates a user-supplied setting before calling CreateEndpoint has no range to validate against and accepts out-of-range values the real service rejects; a client that filters the catalog by Applicability to show only source-side settings shows SOURCE_ONLY settings on target endpoints.
Fix: the catalog records in the DMS service crate's state module (crate::state::endpoint_setting_catalog / EndpointSettingRecord::to_shape, called from src/ops/describe_endpoint_settings.rs) must carry per-setting Applicability, IntValueMin, IntValueMax, Units and DefaultValue instead of a constant Applicability of BOTH.
Traces: dms-catalog-describe-endpoint-settings#task#1 (cluster also covers task#2, task#3, task#26, task#27, task#33, task#34).

---
Cause 2 of 10: the catalog with DdlArtifactsSchema/FailTasksOnLobTruncation/HeartbeatFrequency/MapBooleanAsBoolean/MapJsonbAsClob/MapLongVarcharAs/PluginName/SlotName.
AWS: 200; DdlArtifactsSchema, FailTasksOnLobTruncation, MapBooleanAsBoolean, MapJsonbAsClob and MapLongVarcharAs each carry a restrictive Applicability (SOURCE_ONLY or TARGET_ONLY), and HeartbeatFrequency carries IntValueMin.
Emulator: 200, but those settings report Applicability 'BOTH' and HeartbeatFrequency has no IntValueMin.
Why: as Cause 1.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#4 (cluster also covers task#5, task#6, task#37, task#38).

---
Cause 3 of 10: the data-warehouse catalog (AcceptAnyDate, CompUpdate, ExplicitIds, FileTransferUploadStreams, LoadTimeout, WriteBufferSize, TrimBlanks, TruncateColumns, ...).
AWS: 200; FileTransferUploadStreams carries IntValueMin and IntValueMax.
Emulator: 200 with FileTransferUploadStreams.IntValueMin and .IntValueMax absent.
Why: as Cause 1 -- the upload-stream count has no publishable range, so client-side validation of it is impossible.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#14 (cluster also covers task#15).

---
Cause 4 of 10: the object-store catalog (CsvDelimiter, CsvRowDelimiter, CompressionType, DatePartition* family, DataPageSize, DictPageSizeLimit, RowGroupLength, ParquetVersion, EncodingType, IgnoreHeaderRows, GlueCatalogGeneration, UseCsvNoSupValue, CannedAclForObjects, AddColumnName, CdcInsertsAndUpdates, CdcMaxBatchInterval, CdcMinFileSize, ...).
AWS: 200; a large set of these are TARGET_ONLY (AddColumnName, CannedAclForObjects, CdcInsertsAndUpdates, CdcMaxBatchInterval, CdcMinFileSize, DataPageSize, DictPageSizeLimit, RowGroupLength, ParquetVersion, EncodingType, IgnoreHeaderRows, GlueCatalogGeneration, UseCsvNoSupValue, ParquetTimestampInMillisecond, DatePartitionDelimiter/Enabled/Sequence), and several carry DefaultValue (CompressionType, CsvDelimiter, CsvRowDelimiter, DatePartitionEnabled, EnableStatistics).
Emulator: 200, but each of those reports Applicability 'BOTH' and carries no DefaultValue.
Why: this engine's catalog is overwhelmingly target-side; reporting BOTH makes every one of these appear legal on a source endpoint, and the absent defaults make a client believe an unset setting has no value rather than the documented one.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#16 (cluster also covers task#17).

---
Cause 5 of 10: the catalog where MaxFileSize/ParallelLoadThreads/TargetDbType are target-side.
AWS: 200; MaxFileSize is TARGET_ONLY with IntValueMin 1 / IntValueMax 100000000, ParallelLoadThreads is TARGET_ONLY with DefaultValue '1' and IntValueMin 1 / IntValueMax 5, EventsPollInterval carries IntValueMin 1 / IntValueMax 60.
Emulator: 200, reporting Applicability 'SOURCE_ONLY' for MaxFileSize and ParallelLoadThreads -- the exact opposite of AWS -- and omitting all four bound members and the default.
Why: a client filtering the catalog by endpoint type is told these settings are source-only when AWS says target-only, so it hides settings the user must set and offers settings the service will reject.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#21.

---
Cause 6 of 10: the mainframe-database catalog (CurrentLsn, KeepCsvFiles, LoadTimeout, MaxFileSize, MaxKBytesPerRead, SetDataCaptureChanges, WriteBufferSize).
AWS: 200; MaxKBytesPerRead carries IntValueMin 8.
Emulator: 200 with MaxKBytesPerRead.IntValueMin absent.
Why: as Cause 1 -- the documented floor for the read size is not publishable.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#22 (cluster also covers task#23, task#24).

---
Cause 7 of 10: the commercial-RDBMS catalog where BcpPacketSize is target-side (BcpPacketSize, ControlTablesFileGroup, ForceLobLookup, QuerySingleAlwaysOnNode, ReadBackupOnly, SafeguardPolicy, TlogAccessMode, UseBcpFullLoad, UseThirdPartyBackupDevice).
AWS: 200; BcpPacketSize is TARGET_ONLY with IntValueMin 1 and IntValueMax 100000; UseBcpFullLoad carries its own restrictive Applicability.
Emulator: 200, reporting BcpPacketSize.Applicability 'SOURCE_ONLY' with no IntValueMin/IntValueMax, and the wrong Applicability for UseBcpFullLoad.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#28 (cluster also covers task#29).

---
Cause 8 of 10: the same engine's catalog in its other recorded form.
AWS: 200; BcpPacketSize is TARGET_ONLY with IntValueMin 1 / IntValueMax 100000; ForceLobLookup, SafeguardPolicy, TlogAccessMode and UseBcpFullLoad each carry a restrictive Applicability (ForceLobLookup SOURCE_ONLY).
Emulator: 200 with Applicability 'BOTH' on all of those and no integer bounds on BcpPacketSize.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#30 (cluster also covers task#31).

---
Cause 9 of 10: the enterprise-RDBMS catalog (ArchivedLogDestId, AdditionalArchivedLogDestId, AddSupplementalLogging, AllowSelectNestedTables, ArchivedLogsOnly, CharLengthSemantics, ConvertTimestampWithZoneToUTC, EnableHomogenousTablespace, FailTasksOnLobTruncation, NumberDatatypeScale, OpenTransactionWindow, ParallelAsmReadThreads, ReadAheadBlocks, ReadTableSpaceName, RetryInterval, StandbyDelayTime, UseBFile, UseDirectPathFullLoad, UseLogminerReader, ...).
AWS: 200; the log-reading family is SOURCE_ONLY (AddSupplementalLogging, AdditionalArchivedLogDestId, AllowSelectNestedTables, ArchivedLogDestId, ArchivedLogsOnly and more); ArchivedLogDestId carries IntValueMin 0 / IntValueMax 1000000; OpenTransactionWindow, ParallelAsmReadThreads and RetryInterval carry integer bounds; RetryInterval and StandbyDelayTime additionally carry Units.
Emulator: 200 with Applicability 'BOTH' throughout and no IntValueMin/IntValueMax/Units anywhere.
Why: as Cause 1, with the added loss of Units -- a client cannot tell whether a delay is expressed in seconds or minutes.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#35 (cluster also covers task#36).

---
Cause 10 of 10: the document-database catalog with authentication defaults (AuthMechanism, AuthSource, AuthType, DocsToInvestigate, ExtractDocId, NestingLevel, ReplicateShardCollections, UseUpdateLookUp).
AWS: 200; AuthMechanism carries DefaultValue 'default', AuthType carries DefaultValue 'password', and ReplicateShardCollections carries a restrictive Applicability.
Emulator: 200 with no DefaultValue on AuthMechanism or AuthType and Applicability 'BOTH' on ReplicateShardCollections.
Why: a client that shows the effective configuration of an endpoint it did not set explicitly reports no authentication mechanism at all instead of the documented default.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#32.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 445 steps, 291 passed, score 65.4%). Every cluster below returns the expected status 200 with a divergent body.

Cause 1 (dms-catalog-describe-endpoint-settings#task#1): $.EndpointSettings[Name="EventsPollInterval"].Applicability: value_mismatch (expected 'SOURCE_ONLY', got 'BOTH'); .IntValueMax: missing (expected 60, got None); .IntValueMin: missing (expected 1, got None); $.EndpointSettings[Name="MaxFileSize"].IntValueMax: missing (expected 100000000, got None); $.EndpointSettings[Name="ParallelLoadThreads"].DefaultValue: missing (expected '1', got None).

Cause 2 (task#4): $.EndpointSettings[Name="DdlArtifactsSchema"].Applicability: value_mismatch (expected 'SOURCE_ONLY', got 'BOTH'); $.EndpointSettings[Name="FailTasksOnLobTruncation"].Applicability: value_mismatch; $.EndpointSettings[Name="HeartbeatFrequency"].IntValueMin: missing; plus MapBooleanAsBoolean/MapJsonbAsClob/MapLongVarcharAs .Applicability.

Cause 3 (task#14): $.EndpointSettings[Name="FileTransferUploadStreams"].IntValueMax: missing; .IntValueMin: missing.

Cause 4 (task#16): $.EndpointSettings[Name="AddColumnName"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'BOTH'); $.EndpointSettings[Name="CannedAclForObjects"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'BOTH'); $.EndpointSettings[Name="CdcInsertsAndUpdates"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'BOTH'); $.EndpointSettings[Name="CdcMaxBatchInterval"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'BOTH'); $.EndpointSettings[Name="CompressionType"].DefaultValue, CsvDelimiter.DefaultValue, CsvRowDelimiter.DefaultValue, DatePartitionEnabled.DefaultValue, EnableStatistics.DefaultValue: missing.

Cause 5 (task#21): $.EndpointSettings[Name="MaxFileSize"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'SOURCE_ONLY'); .IntValueMax: missing (expected 100000000, got None); .IntValueMin: missing (expected 1, got None); $.EndpointSettings[Name="ParallelLoadThreads"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'SOURCE_ONLY'); .DefaultValue: missing (expected '1', got None); .IntValueMax: missing (expected 5, got None); $.EndpointSettings[Name="EventsPollInterval"].IntValueMax: missing (expected 60, got None).

Cause 6 (task#22): $.EndpointSettings[Name="MaxKBytesPerRead"].IntValueMin: missing (expected 8, got None).

Cause 7 (task#28): $.EndpointSettings[Name="BcpPacketSize"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'SOURCE_ONLY'); .IntValueMax: missing (expected 100000, got None); .IntValueMin: missing (expected 1, got None); $.EndpointSettings[Name="UseBcpFullLoad"].Applicability in the cluster key.

Cause 8 (task#30): $.EndpointSettings[Name="BcpPacketSize"].Applicability: value_mismatch (expected 'TARGET_ONLY', got 'BOTH'); .IntValueMax/.IntValueMin: missing; $.EndpointSettings[Name="ForceLobLookup"].Applicability: value_mismatch (expected 'SOURCE_ONLY', got 'BOTH'); SafeguardPolicy.Applicability, TlogAccessMode.Applicability, UseBcpFullLoad.Applicability in the cluster key.

Cause 9 (task#35): $.EndpointSettings[Name="AddSupplementalLogging"].Applicability: value_mismatch (expected 'SOURCE_ONLY', got 'BOTH'); $.EndpointSettings[Name="AdditionalArchivedLogDestId"].Applicability: value_mismatch (expected 'SOURCE_ONLY', got 'BOTH'); $.EndpointSettings[Name="AllowSelectNestedTables"].Applicability: value_mismatch; $.EndpointSettings[Name="ArchivedLogDestId"].IntValueMax: missing (expected 1000000, got None); .IntValueMin: missing (expected 0, got None); $.EndpointSettings[Name="ArchivedLogsOnly"].Applicability: value_mismatch (expected 'SOURCE_ONLY', got 'BOTH'); RetryInterval.Units and StandbyDelayTime.Units in the cluster key.

Cause 10 (task#32): $.EndpointSettings[Name="AuthMechanism"].DefaultValue: missing (expected 'default', got None); $.EndpointSettings[Name="AuthType"].DefaultValue: missing (expected 'password', got None); ReplicateShardCollections.Applicability in the cluster key.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture dms-catalog-describe-endpoint-settings and compare the 200 bodies of steps task#1, task#4, task#14, task#16, task#21, task#22, task#28, task#30, task#32 and task#35 against the recording.
3. For each, inspect the Applicability member of the settings named in the evidence (the emulator answers 'BOTH', or SOURCE_ONLY where AWS says TARGET_ONLY) and the absent IntValueMin/IntValueMax/Units/DefaultValue members.
4. Equivalently, call DescribeEndpointSettings against the emulator's data listener with each of those EngineName values and inspect the EndpointSettings list.
