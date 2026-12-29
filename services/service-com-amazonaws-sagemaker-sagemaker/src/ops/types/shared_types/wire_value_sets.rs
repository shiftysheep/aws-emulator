// SPDX-License-Identifier: CC0-1.0

//! The value set of every enumeration this service's shapes reach: one slice per modelled
//! enumeration, holding the values that enumeration accepts on the wire.
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the parent
//! re-exports everything declared here, so every path that named one of these still
//! resolves. Split off so no file in this crate runs past the project's length limit.
#![allow(unused_imports)]

use super::*;

/// The values `AIBenchmarkJobStatus` accepts on the wire.
pub const A_I_BENCHMARK_JOB_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `AICapacityReservationPreference` accepts on the wire.
pub const A_I_CAPACITY_RESERVATION_PREFERENCE_VALUES: &[&str] = &["capacity-reservations-only"];


/// The values `AIRecommendationCurrency` accepts on the wire.
pub const A_I_RECOMMENDATION_CURRENCY_VALUES: &[&str] = &["USD"];


/// The values `AIRecommendationInferenceFramework` accepts on the wire.
pub const A_I_RECOMMENDATION_INFERENCE_FRAMEWORK_VALUES: &[&str] = &["LMI", "VLLM"];


/// The values `AIRecommendationInstanceType` accepts on the wire.
pub const A_I_RECOMMENDATION_INSTANCE_TYPE_VALUES: &[&str] = &["ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.p3.16xlarge", "ml.p3.2xlarge", "ml.p3.8xlarge", "ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5.4xlarge", "ml.p5e.48xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge"];


/// The values `AIRecommendationJobStatus` accepts on the wire.
pub const A_I_RECOMMENDATION_JOB_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `AIRecommendationMetric` accepts on the wire.
pub const A_I_RECOMMENDATION_METRIC_VALUES: &[&str] = &["cost", "cost-per-million-tokens", "request-latency-ms", "requests-per-second", "throughput", "ttft-ms"];


/// The values `AIRecommendationOptimizationType` accepts on the wire.
pub const A_I_RECOMMENDATION_OPTIMIZATION_TYPE_VALUES: &[&str] = &["KernelTuning", "SpeculativeDecoding"];


/// The values `AIRecommendationRoutingStrategy` accepts on the wire.
pub const A_I_RECOMMENDATION_ROUTING_STRATEGY_VALUES: &[&str] = &["LEAST_OUTSTANDING_REQUESTS", "RANDOM"];


/// The values `AIRecommendationStat` accepts on the wire.
pub const A_I_RECOMMENDATION_STAT_VALUES: &[&str] = &["average", "max", "min", "p50", "p90", "p95", "p99"];


/// The values `AIRecommendationTargetEvaluationMetric` accepts on the wire.
pub const A_I_RECOMMENDATION_TARGET_EVALUATION_METRIC_VALUES: &[&str] = &["concurrency", "cost", "cost-per-million-tokens", "request-latency-ms", "requests-per-second", "throughput", "ttft-ms"];


/// The values `AIRecommendationTargetResult` accepts on the wire.
pub const A_I_RECOMMENDATION_TARGET_RESULT_VALUES: &[&str] = &["MET", "NOT_MET"];


/// The values `AccessControlStatus` accepts on the wire.
pub const ACCESS_CONTROL_STATUS_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `AccountDefaultStatus` accepts on the wire.
pub const ACCOUNT_DEFAULT_STATUS_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `ActionStatus` accepts on the wire.
pub const ACTION_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping", "Unknown"];


/// The values `ActivationState` accepts on the wire.
pub const ACTIVATION_STATE_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `ActiveClusterOperationName` accepts on the wire.
pub const ACTIVE_CLUSTER_OPERATION_NAME_VALUES: &[&str] = &["Scaling"];


/// The values `AdditionalS3DataSourceDataType` accepts on the wire.
pub const ADDITIONAL_S3_DATA_SOURCE_DATA_TYPE_VALUES: &[&str] = &["S3Object", "S3Prefix"];


/// The values `AggregationTransformationValue` accepts on the wire.
pub const AGGREGATION_TRANSFORMATION_VALUE_VALUES: &[&str] = &["avg", "first", "max", "min", "sum"];


/// The values `AlgorithmSortBy` accepts on the wire.
pub const ALGORITHM_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `AlgorithmStatus` accepts on the wire.
pub const ALGORITHM_STATUS_VALUES: &[&str] = &["Completed", "Deleting", "Failed", "InProgress", "Pending"];


/// The values `AppImageConfigSortKey` accepts on the wire.
pub const APP_IMAGE_CONFIG_SORT_KEY_VALUES: &[&str] = &["CreationTime", "LastModifiedTime", "Name"];


/// The values `AppInstanceType` accepts on the wire.
pub const APP_INSTANCE_TYPE_VALUES: &[&str] = &["ml.c5.12xlarge", "ml.c5.18xlarge", "ml.c5.24xlarge", "ml.c5.2xlarge", "ml.c5.4xlarge", "ml.c5.9xlarge", "ml.c5.large", "ml.c5.xlarge", "ml.c6i.12xlarge", "ml.c6i.16xlarge", "ml.c6i.24xlarge", "ml.c6i.2xlarge", "ml.c6i.32xlarge", "ml.c6i.4xlarge", "ml.c6i.8xlarge", "ml.c6i.large", "ml.c6i.xlarge", "ml.c6id.12xlarge", "ml.c6id.16xlarge", "ml.c6id.24xlarge", "ml.c6id.2xlarge", "ml.c6id.32xlarge", "ml.c6id.4xlarge", "ml.c6id.8xlarge", "ml.c6id.large", "ml.c6id.xlarge", "ml.c7i.12xlarge", "ml.c7i.16xlarge", "ml.c7i.24xlarge", "ml.c7i.2xlarge", "ml.c7i.48xlarge", "ml.c7i.4xlarge", "ml.c7i.8xlarge", "ml.c7i.large", "ml.c7i.xlarge", "ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.geospatial.interactive", "ml.m5.12xlarge", "ml.m5.16xlarge", "ml.m5.24xlarge", "ml.m5.2xlarge", "ml.m5.4xlarge", "ml.m5.8xlarge", "ml.m5.large", "ml.m5.xlarge", "ml.m5d.12xlarge", "ml.m5d.16xlarge", "ml.m5d.24xlarge", "ml.m5d.2xlarge", "ml.m5d.4xlarge", "ml.m5d.8xlarge", "ml.m5d.large", "ml.m5d.xlarge", "ml.m6i.12xlarge", "ml.m6i.16xlarge", "ml.m6i.24xlarge", "ml.m6i.2xlarge", "ml.m6i.32xlarge", "ml.m6i.4xlarge", "ml.m6i.8xlarge", "ml.m6i.large", "ml.m6i.xlarge", "ml.m6id.12xlarge", "ml.m6id.16xlarge", "ml.m6id.24xlarge", "ml.m6id.2xlarge", "ml.m6id.32xlarge", "ml.m6id.4xlarge", "ml.m6id.8xlarge", "ml.m6id.large", "ml.m6id.xlarge", "ml.m7i.12xlarge", "ml.m7i.16xlarge", "ml.m7i.24xlarge", "ml.m7i.2xlarge", "ml.m7i.48xlarge", "ml.m7i.4xlarge", "ml.m7i.8xlarge", "ml.m7i.large", "ml.m7i.xlarge", "ml.p3.16xlarge", "ml.p3.2xlarge", "ml.p3.8xlarge", "ml.p3dn.24xlarge", "ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5.4xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge", "ml.r5.12xlarge", "ml.r5.16xlarge", "ml.r5.24xlarge", "ml.r5.2xlarge", "ml.r5.4xlarge", "ml.r5.8xlarge", "ml.r5.large", "ml.r5.xlarge", "ml.r6i.12xlarge", "ml.r6i.16xlarge", "ml.r6i.24xlarge", "ml.r6i.2xlarge", "ml.r6i.32xlarge", "ml.r6i.4xlarge", "ml.r6i.8xlarge", "ml.r6i.large", "ml.r6i.xlarge", "ml.r6id.12xlarge", "ml.r6id.16xlarge", "ml.r6id.24xlarge", "ml.r6id.2xlarge", "ml.r6id.32xlarge", "ml.r6id.4xlarge", "ml.r6id.8xlarge", "ml.r6id.large", "ml.r6id.xlarge", "ml.r7i.12xlarge", "ml.r7i.16xlarge", "ml.r7i.24xlarge", "ml.r7i.2xlarge", "ml.r7i.48xlarge", "ml.r7i.4xlarge", "ml.r7i.8xlarge", "ml.r7i.large", "ml.r7i.xlarge", "ml.t3.2xlarge", "ml.t3.large", "ml.t3.medium", "ml.t3.micro", "ml.t3.small", "ml.t3.xlarge", "ml.trn1.2xlarge", "ml.trn1.32xlarge", "ml.trn1n.32xlarge", "system"];


/// The values `AppNetworkAccessType` accepts on the wire.
pub const APP_NETWORK_ACCESS_TYPE_VALUES: &[&str] = &["PublicInternetOnly", "VpcOnly"];


/// The values `AppSecurityGroupManagement` accepts on the wire.
pub const APP_SECURITY_GROUP_MANAGEMENT_VALUES: &[&str] = &["Customer", "Service"];


/// The values `AppSortKey` accepts on the wire.
pub const APP_SORT_KEY_VALUES: &[&str] = &["CreationTime"];


/// The values `AppStatus` accepts on the wire.
pub const APP_STATUS_VALUES: &[&str] = &["Deleted", "Deleting", "Failed", "InService", "Pending"];


/// The values `AppType` accepts on the wire.
pub const APP_TYPE_VALUES: &[&str] = &["Canvas", "CodeEditor", "DetailedProfiler", "JupyterLab", "JupyterServer", "KernelGateway", "RSessionGateway", "RStudioServerPro", "TensorBoard"];


/// The values `ArtifactSourceIdType` accepts on the wire.
pub const ARTIFACT_SOURCE_ID_TYPE_VALUES: &[&str] = &["Custom", "MD5Hash", "S3ETag", "S3Version"];


/// The values `AssemblyType` accepts on the wire.
pub const ASSEMBLY_TYPE_VALUES: &[&str] = &["Line", "None"];


/// The values `AssociationEdgeType` accepts on the wire.
pub const ASSOCIATION_EDGE_TYPE_VALUES: &[&str] = &["AssociatedWith", "ContributedTo", "DerivedFrom", "Produced", "SameAs"];


/// The values `AsyncNotificationTopicTypes` accepts on the wire.
pub const ASYNC_NOTIFICATION_TOPIC_TYPES_VALUES: &[&str] = &["ERROR_NOTIFICATION_TOPIC", "SUCCESS_NOTIFICATION_TOPIC"];


/// The values `AthenaResultCompressionType` accepts on the wire.
pub const ATHENA_RESULT_COMPRESSION_TYPE_VALUES: &[&str] = &["GZIP", "SNAPPY", "ZLIB"];


/// The values `AthenaResultFormat` accepts on the wire.
pub const ATHENA_RESULT_FORMAT_VALUES: &[&str] = &["AVRO", "JSON", "ORC", "PARQUET", "TEXTFILE"];


/// The values `AuthMode` accepts on the wire.
pub const AUTH_MODE_VALUES: &[&str] = &["IAM", "SSO"];


/// The values `AutoMLAlgorithm` accepts on the wire.
pub const AUTO_M_L_ALGORITHM_VALUES: &[&str] = &["arima", "catboost", "cnn-qr", "deepar", "ets", "extra-trees", "fastai", "lightgbm", "linear-learner", "mlp", "nn-torch", "npts", "prophet", "randomforest", "xgboost"];


/// The values `AutoMLChannelType` accepts on the wire.
pub const AUTO_M_L_CHANNEL_TYPE_VALUES: &[&str] = &["training", "validation"];


/// The values `AutoMLJobObjectiveType` accepts on the wire.
pub const AUTO_M_L_JOB_OBJECTIVE_TYPE_VALUES: &[&str] = &["Maximize", "Minimize"];


/// The values `AutoMLJobSecondaryStatus` accepts on the wire.
pub const AUTO_M_L_JOB_SECONDARY_STATUS_VALUES: &[&str] = &["AnalyzingData", "CandidateDefinitionsGenerated", "Completed", "DeployingModel", "ExplainabilityError", "Failed", "FeatureEngineering", "GeneratingExplainabilityReport", "GeneratingModelInsightsReport", "MaxAutoMLJobRuntimeReached", "MaxCandidatesReached", "ModelDeploymentError", "ModelInsightsError", "ModelTuning", "PreTraining", "Starting", "Stopped", "Stopping", "TrainingModels"];


/// The values `AutoMLJobStatus` accepts on the wire.
pub const AUTO_M_L_JOB_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `AutoMLMetricEnum` accepts on the wire.
pub const AUTO_M_L_METRIC_ENUM_VALUES: &[&str] = &["AUC", "Accuracy", "AverageWeightedQuantileLoss", "BalancedAccuracy", "F1", "F1macro", "MAE", "MAPE", "MASE", "MSE", "Precision", "PrecisionMacro", "R2", "RMSE", "Recall", "RecallMacro", "WAPE"];


/// The values `AutoMLMetricExtendedEnum` accepts on the wire.
pub const AUTO_M_L_METRIC_EXTENDED_ENUM_VALUES: &[&str] = &["AUC", "Accuracy", "AverageWeightedQuantileLoss", "BalancedAccuracy", "F1", "F1macro", "InferenceLatency", "LogLoss", "MAE", "MAPE", "MASE", "MSE", "Perplexity", "Precision", "PrecisionMacro", "R2", "RMSE", "Recall", "RecallMacro", "Rouge1", "Rouge2", "RougeL", "RougeLSum", "TrainingLoss", "ValidationLoss", "WAPE"];


/// The values `AutoMLMode` accepts on the wire.
pub const AUTO_M_L_MODE_VALUES: &[&str] = &["AUTO", "ENSEMBLING", "HYPERPARAMETER_TUNING"];


/// The values `AutoMLProblemTypeConfigName` accepts on the wire.
pub const AUTO_M_L_PROBLEM_TYPE_CONFIG_NAME_VALUES: &[&str] = &["ImageClassification", "Tabular", "TextClassification", "TextGeneration", "TimeSeriesForecasting"];


/// The values `AutoMLProcessingUnit` accepts on the wire.
pub const AUTO_M_L_PROCESSING_UNIT_VALUES: &[&str] = &["CPU", "GPU"];


/// The values `AutoMLS3DataType` accepts on the wire.
pub const AUTO_M_L_S3_DATA_TYPE_VALUES: &[&str] = &["AugmentedManifestFile", "ManifestFile", "S3Prefix"];


/// The values `AutoMLSortBy` accepts on the wire.
pub const AUTO_M_L_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `AutoMLSortOrder` accepts on the wire.
pub const AUTO_M_L_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `AutoMountHomeEFS` accepts on the wire.
pub const AUTO_MOUNT_HOME_E_F_S_VALUES: &[&str] = &["DefaultAsDomain", "Disabled", "Enabled"];


/// The values `AutotuneMode` accepts on the wire.
pub const AUTOTUNE_MODE_VALUES: &[&str] = &["Enabled"];


/// The values `AvailabilityZoneBalanceEnforcementMode` accepts on the wire.
pub const AVAILABILITY_ZONE_BALANCE_ENFORCEMENT_MODE_VALUES: &[&str] = &["PERMISSIVE"];


/// The values `AwsManagedHumanLoopRequestSource` accepts on the wire.
pub const AWS_MANAGED_HUMAN_LOOP_REQUEST_SOURCE_VALUES: &[&str] = &["AWS/Rekognition/DetectModerationLabels/Image/V3", "AWS/Textract/AnalyzeDocument/Forms/V1"];


/// The values `BatchAddClusterNodesErrorCode` accepts on the wire.
pub const BATCH_ADD_CLUSTER_NODES_ERROR_CODE_VALUES: &[&str] = &["IncompatibleAvailabilityZones", "IncompatibleInstanceTypes", "InstanceGroupNotFound", "InvalidInstanceGroupStatus"];


/// The values `BatchDeleteClusterNodesErrorCode` accepts on the wire.
pub const BATCH_DELETE_CLUSTER_NODES_ERROR_CODE_VALUES: &[&str] = &["InvalidNodeStatus", "NodeIdInUse", "NodeIdNotFound"];


/// The values `BatchRebootClusterNodesErrorCode` accepts on the wire.
pub const BATCH_REBOOT_CLUSTER_NODES_ERROR_CODE_VALUES: &[&str] = &["InstanceIdInUse", "InstanceIdNotFound", "InternalServerError", "InvalidInstanceStatus"];


/// The values `BatchReplaceClusterNodesErrorCode` accepts on the wire.
pub const BATCH_REPLACE_CLUSTER_NODES_ERROR_CODE_VALUES: &[&str] = &["InstanceIdInUse", "InstanceIdNotFound", "InternalServerError", "InvalidInstanceStatus"];


/// The values `BatchStrategy` accepts on the wire.
pub const BATCH_STRATEGY_VALUES: &[&str] = &["MultiRecord", "SingleRecord"];


/// The values `BooleanOperator` accepts on the wire.
pub const BOOLEAN_OPERATOR_VALUES: &[&str] = &["And", "Or"];


/// The values `CandidateSortBy` accepts on the wire.
pub const CANDIDATE_SORT_BY_VALUES: &[&str] = &["CreationTime", "FinalObjectiveMetricValue", "Status"];


/// The values `CandidateStatus` accepts on the wire.
pub const CANDIDATE_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `CandidateStepType` accepts on the wire.
pub const CANDIDATE_STEP_TYPE_VALUES: &[&str] = &["AWS::SageMaker::ProcessingJob", "AWS::SageMaker::TrainingJob", "AWS::SageMaker::TransformJob"];


/// The values `CapacityReservationEndpointSharing` accepts on the wire.
pub const CAPACITY_RESERVATION_ENDPOINT_SHARING_VALUES: &[&str] = &["MultipleEndpoints", "SingleEndpoint"];


/// The values `CapacityReservationFilterName` accepts on the wire.
pub const CAPACITY_RESERVATION_FILTER_NAME_VALUES: &[&str] = &["Status"];


/// The values `CapacityReservationMatchCriteria` accepts on the wire.
pub const CAPACITY_RESERVATION_MATCH_CRITERIA_VALUES: &[&str] = &["Open", "Targeted"];


/// The values `CapacityReservationOptInStatus` accepts on the wire.
pub const CAPACITY_RESERVATION_OPT_IN_STATUS_VALUES: &[&str] = &["Active", "Inactive", "Pending"];


/// The values `CapacityReservationPreference` accepts on the wire.
pub const CAPACITY_RESERVATION_PREFERENCE_VALUES: &[&str] = &["capacity-reservations-only"];


/// The values `CapacityReservationResourceType` accepts on the wire.
pub const CAPACITY_RESERVATION_RESOURCE_TYPE_VALUES: &[&str] = &["Endpoints", "HyperPodClusters"];


/// The values `CapacityReservationStatus` accepts on the wire.
pub const CAPACITY_RESERVATION_STATUS_VALUES: &[&str] = &["Active", "Expired", "Scheduled"];


/// The values `CapacityReservationType` accepts on the wire.
pub const CAPACITY_RESERVATION_TYPE_VALUES: &[&str] = &["CRG", "ODCR"];


/// The values `CapacitySizeType` accepts on the wire.
pub const CAPACITY_SIZE_TYPE_VALUES: &[&str] = &["CAPACITY_PERCENT", "INSTANCE_COUNT"];


/// The values `CaptureMode` accepts on the wire.
pub const CAPTURE_MODE_VALUES: &[&str] = &["Input", "InputAndOutput", "Output"];


/// The values `CaptureStatus` accepts on the wire.
pub const CAPTURE_STATUS_VALUES: &[&str] = &["Started", "Stopped"];


/// The values `ClarifyFeatureType` accepts on the wire.
pub const CLARIFY_FEATURE_TYPE_VALUES: &[&str] = &["categorical", "numerical", "text"];


/// The values `ClarifyTextGranularity` accepts on the wire.
pub const CLARIFY_TEXT_GRANULARITY_VALUES: &[&str] = &["paragraph", "sentence", "token"];


/// The values `ClarifyTextLanguage` accepts on the wire.
pub const CLARIFY_TEXT_LANGUAGE_VALUES: &[&str] = &["af", "ar", "bg", "bn", "ca", "cs", "da", "de", "el", "en", "es", "et", "eu", "fa", "fi", "fr", "ga", "gu", "he", "hi", "hr", "hu", "hy", "id", "is", "it", "kn", "ky", "lb", "lij", "lt", "lv", "mk", "ml", "mr", "nb", "ne", "nl", "pl", "pt", "ro", "ru", "sa", "si", "sk", "sl", "sq", "sr", "sv", "ta", "te", "tl", "tn", "tr", "tt", "uk", "ur", "xx", "yo", "zh"];


/// The values `CleanupFailureErrorCode` accepts on the wire.
pub const CLEANUP_FAILURE_ERROR_CODE_VALUES: &[&str] = &["ClientError", "InternalFailure"];


/// The values `ClusterAutoScalerType` accepts on the wire.
pub const CLUSTER_AUTO_SCALER_TYPE_VALUES: &[&str] = &["Karpenter"];


/// The values `ClusterAutoScalingMode` accepts on the wire.
pub const CLUSTER_AUTO_SCALING_MODE_VALUES: &[&str] = &["Disable", "Enable"];


/// The values `ClusterAutoScalingStatus` accepts on the wire.
pub const CLUSTER_AUTO_SCALING_STATUS_VALUES: &[&str] = &["Creating", "Deleting", "Failed", "InService"];


/// The values `ClusterCapacityType` accepts on the wire.
pub const CLUSTER_CAPACITY_TYPE_VALUES: &[&str] = &["OnDemand", "Spot"];


/// The values `ClusterConfigMode` accepts on the wire.
pub const CLUSTER_CONFIG_MODE_VALUES: &[&str] = &["Disable", "Enable"];


/// The values `ClusterEventLevel` accepts on the wire.
pub const CLUSTER_EVENT_LEVEL_VALUES: &[&str] = &["Error", "Info", "Warn"];


/// The values `ClusterEventResourceType` accepts on the wire.
pub const CLUSTER_EVENT_RESOURCE_TYPE_VALUES: &[&str] = &["Cluster", "Instance", "InstanceGroup"];


/// The values `ClusterFSxLustreDeletionPolicy` accepts on the wire.
pub const CLUSTER_F_SX_LUSTRE_DELETION_POLICY_VALUES: &[&str] = &["DeleteIfNotUsed", "Keep"];


/// The values `ClusterImageVersionStatus` accepts on the wire.
pub const CLUSTER_IMAGE_VERSION_STATUS_VALUES: &[&str] = &["EndOfLife", "SecurityUpdateRequired", "UpToDate", "UpdateAvailable"];


/// The values `ClusterInstanceStatus` accepts on the wire.
pub const CLUSTER_INSTANCE_STATUS_VALUES: &[&str] = &["AttachInProgress", "DeepHealthCheckInProgress", "DetachInProgress", "Failure", "NotFound", "Pending", "Running", "ShuttingDown", "SystemUpdating"];


/// The values `ClusterInstanceType` accepts on the wire.
pub const CLUSTER_INSTANCE_TYPE_VALUES: &[&str] = &["ml.c5.12xlarge", "ml.c5.18xlarge", "ml.c5.24xlarge", "ml.c5.2xlarge", "ml.c5.4xlarge", "ml.c5.9xlarge", "ml.c5.large", "ml.c5.xlarge", "ml.c5n.18xlarge", "ml.c5n.2xlarge", "ml.c5n.4xlarge", "ml.c5n.9xlarge", "ml.c5n.large", "ml.c6a.12xlarge", "ml.c6a.16xlarge", "ml.c6a.24xlarge", "ml.c6a.2xlarge", "ml.c6a.32xlarge", "ml.c6a.48xlarge", "ml.c6a.4xlarge", "ml.c6a.8xlarge", "ml.c6a.large", "ml.c6a.xlarge", "ml.c6g.12xlarge", "ml.c6g.16xlarge", "ml.c6g.2xlarge", "ml.c6g.4xlarge", "ml.c6g.8xlarge", "ml.c6g.large", "ml.c6g.medium", "ml.c6g.xlarge", "ml.c6i.12xlarge", "ml.c6i.16xlarge", "ml.c6i.24xlarge", "ml.c6i.2xlarge", "ml.c6i.32xlarge", "ml.c6i.4xlarge", "ml.c6i.8xlarge", "ml.c6i.large", "ml.c6i.xlarge", "ml.c7g.12xlarge", "ml.c7g.16xlarge", "ml.c7g.2xlarge", "ml.c7g.4xlarge", "ml.c7g.8xlarge", "ml.c7g.large", "ml.c7g.medium", "ml.c7g.xlarge", "ml.c8a.16xlarge", "ml.c8g.12xlarge", "ml.c8g.16xlarge", "ml.c8g.24xlarge", "ml.c8g.2xlarge", "ml.c8g.48xlarge", "ml.c8g.4xlarge", "ml.c8g.8xlarge", "ml.c8g.large", "ml.c8g.medium", "ml.c8g.xlarge", "ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.gr6.4xlarge", "ml.gr6.8xlarge", "ml.i3en.12xlarge", "ml.i3en.24xlarge", "ml.i3en.2xlarge", "ml.i3en.3xlarge", "ml.i3en.6xlarge", "ml.i3en.large", "ml.i3en.xlarge", "ml.m5.12xlarge", "ml.m5.16xlarge", "ml.m5.24xlarge", "ml.m5.2xlarge", "ml.m5.4xlarge", "ml.m5.8xlarge", "ml.m5.large", "ml.m5.xlarge", "ml.m6a.12xlarge", "ml.m6a.16xlarge", "ml.m6a.24xlarge", "ml.m6a.2xlarge", "ml.m6a.32xlarge", "ml.m6a.48xlarge", "ml.m6a.4xlarge", "ml.m6a.8xlarge", "ml.m6a.large", "ml.m6a.xlarge", "ml.m6g.12xlarge", "ml.m6g.16xlarge", "ml.m6g.2xlarge", "ml.m6g.4xlarge", "ml.m6g.8xlarge", "ml.m6g.large", "ml.m6g.medium", "ml.m6g.xlarge", "ml.m6i.12xlarge", "ml.m6i.16xlarge", "ml.m6i.24xlarge", "ml.m6i.2xlarge", "ml.m6i.32xlarge", "ml.m6i.4xlarge", "ml.m6i.8xlarge", "ml.m6i.large", "ml.m6i.xlarge", "ml.m7g.12xlarge", "ml.m7g.16xlarge", "ml.m7g.2xlarge", "ml.m7g.4xlarge", "ml.m7g.8xlarge", "ml.m7g.large", "ml.m7g.medium", "ml.m7g.xlarge", "ml.m7i.12xlarge", "ml.m7i.16xlarge", "ml.m7i.24xlarge", "ml.m7i.2xlarge", "ml.m7i.48xlarge", "ml.m7i.4xlarge", "ml.m7i.8xlarge", "ml.m7i.large", "ml.m7i.xlarge", "ml.m8a.16xlarge", "ml.m8g.12xlarge", "ml.m8g.16xlarge", "ml.m8g.24xlarge", "ml.m8g.2xlarge", "ml.m8g.48xlarge", "ml.m8g.4xlarge", "ml.m8g.8xlarge", "ml.m8g.large", "ml.m8g.medium", "ml.m8g.xlarge", "ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5.4xlarge", "ml.p5e.48xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge", "ml.p6-b300.48xlarge", "ml.p6e-gb200.36xlarge", "ml.r5d.16xlarge", "ml.r6i.12xlarge", "ml.r6i.16xlarge", "ml.r6i.24xlarge", "ml.r6i.2xlarge", "ml.r6i.32xlarge", "ml.r6i.4xlarge", "ml.r6i.8xlarge", "ml.r6i.large", "ml.r6i.xlarge", "ml.r7i.12xlarge", "ml.r7i.16xlarge", "ml.r7i.24xlarge", "ml.r7i.2xlarge", "ml.r7i.48xlarge", "ml.r7i.4xlarge", "ml.r7i.8xlarge", "ml.r7i.large", "ml.r7i.xlarge", "ml.t3.2xlarge", "ml.t3.large", "ml.t3.medium", "ml.t3.xlarge", "ml.trn1.32xlarge", "ml.trn1n.32xlarge", "ml.trn2.3xlarge", "ml.trn2.48xlarge"];


/// The values `ClusterInterfaceType` accepts on the wire.
pub const CLUSTER_INTERFACE_TYPE_VALUES: &[&str] = &["efa", "efa-only"];


/// The values `ClusterKubernetesTaintEffect` accepts on the wire.
pub const CLUSTER_KUBERNETES_TAINT_EFFECT_VALUES: &[&str] = &["NoExecute", "NoSchedule", "PreferNoSchedule"];


/// The values `ClusterNodeProvisioningMode` accepts on the wire.
pub const CLUSTER_NODE_PROVISIONING_MODE_VALUES: &[&str] = &["Continuous"];


/// The values `ClusterNodeRecovery` accepts on the wire.
pub const CLUSTER_NODE_RECOVERY_VALUES: &[&str] = &["Automatic", "None"];


/// The values `ClusterOnDrainTimeout` accepts on the wire.
pub const CLUSTER_ON_DRAIN_TIMEOUT_VALUES: &[&str] = &["Force", "Skip"];


/// The values `ClusterOperationSortBy` accepts on the wire.
pub const CLUSTER_OPERATION_SORT_BY_VALUES: &[&str] = &["CreationTime"];


/// The values `ClusterOperationStatus` accepts on the wire.
pub const CLUSTER_OPERATION_STATUS_VALUES: &[&str] = &["Done", "InProgress", "Superseded"];


/// The values `ClusterOperationType` accepts on the wire.
pub const CLUSTER_OPERATION_TYPE_VALUES: &[&str] = &["DeepHealthCheck", "Scaling"];


/// The values `ClusterPatchingStrategy` accepts on the wire.
pub const CLUSTER_PATCHING_STRATEGY_VALUES: &[&str] = &["DrainFirst", "WhenAllIdle", "WhenIdle"];


/// The values `ClusterSlurmConfigStrategy` accepts on the wire.
pub const CLUSTER_SLURM_CONFIG_STRATEGY_VALUES: &[&str] = &["Managed", "Merge", "Overwrite"];


/// The values `ClusterSlurmNodeType` accepts on the wire.
pub const CLUSTER_SLURM_NODE_TYPE_VALUES: &[&str] = &["Compute", "Controller", "Login"];


/// The values `ClusterSortBy` accepts on the wire.
pub const CLUSTER_SORT_BY_VALUES: &[&str] = &["CREATION_TIME", "NAME"];


/// The values `ClusterStatus` accepts on the wire.
pub const CLUSTER_STATUS_VALUES: &[&str] = &["Creating", "Deleting", "Failed", "InService", "RollingBack", "SystemUpdating", "Updating"];


/// The values `CodeRepositorySortBy` accepts on the wire.
pub const CODE_REPOSITORY_SORT_BY_VALUES: &[&str] = &["CreationTime", "LastModifiedTime", "Name"];


/// The values `CodeRepositorySortOrder` accepts on the wire.
pub const CODE_REPOSITORY_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `CollectionType` accepts on the wire.
pub const COLLECTION_TYPE_VALUES: &[&str] = &["List", "Set", "Vector"];


/// The values `CompilationJobStatus` accepts on the wire.
pub const COMPILATION_JOB_STATUS_VALUES: &[&str] = &["COMPLETED", "FAILED", "INPROGRESS", "STARTING", "STOPPED", "STOPPING"];


/// The values `CompleteOnConvergence` accepts on the wire.
pub const COMPLETE_ON_CONVERGENCE_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `CompressionType` accepts on the wire.
pub const COMPRESSION_TYPE_VALUES: &[&str] = &["Gzip", "None"];


/// The values `ConditionOutcome` accepts on the wire.
pub const CONDITION_OUTCOME_VALUES: &[&str] = &["False", "True"];


/// The values `ContainerMode` accepts on the wire.
pub const CONTAINER_MODE_VALUES: &[&str] = &["MultiModel", "SingleModel"];


/// The values `ContentClassifier` accepts on the wire.
pub const CONTENT_CLASSIFIER_VALUES: &[&str] = &["FreeOfAdultContent", "FreeOfPersonallyIdentifiableInformation"];


/// The values `CrossAccountFilterOption` accepts on the wire.
pub const CROSS_ACCOUNT_FILTER_OPTION_VALUES: &[&str] = &["CrossAccount", "SameAccount"];


/// The values `CustomizationTechnique` accepts on the wire.
pub const CUSTOMIZATION_TECHNIQUE_VALUES: &[&str] = &["DPO", "RLAIF", "RLVR", "SFT"];


/// The values `DataDistributionType` accepts on the wire.
pub const DATA_DISTRIBUTION_TYPE_VALUES: &[&str] = &["FullyReplicated", "ShardedByS3Key"];


/// The values `DataSourceName` accepts on the wire.
pub const DATA_SOURCE_NAME_VALUES: &[&str] = &["SalesforceGenie", "Snowflake"];


/// The values `DatabaseConfigurationRollbackStatus` accepts on the wire.
pub const DATABASE_CONFIGURATION_ROLLBACK_STATUS_VALUES: &[&str] = &["NotApplicable", "RevertFailed", "Reverted"];


/// The values `DcgmMetricLevel` accepts on the wire.
pub const DCGM_METRIC_LEVEL_VALUES: &[&str] = &["ADVANCED", "BASIC", "DISABLED"];


/// The values `DeepHealthCheckType` accepts on the wire.
pub const DEEP_HEALTH_CHECK_TYPE_VALUES: &[&str] = &["InstanceConnectivity", "InstanceStress", "MultiNodeTrainingValidation"];


/// The values `DetailedAlgorithmStatus` accepts on the wire.
pub const DETAILED_ALGORITHM_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "NotStarted"];


/// The values `DetailedModelPackageStatus` accepts on the wire.
pub const DETAILED_MODEL_PACKAGE_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "NotStarted"];


/// The values `DeviceDeploymentStatus` accepts on the wire.
pub const DEVICE_DEPLOYMENT_STATUS_VALUES: &[&str] = &["DEPLOYED", "FAILED", "INPROGRESS", "READYTODEPLOY", "STOPPED", "STOPPING"];


/// The values `DeviceSubsetType` accepts on the wire.
pub const DEVICE_SUBSET_TYPE_VALUES: &[&str] = &["NAMECONTAINS", "PERCENTAGE", "SELECTION"];


/// The values `DirectInternetAccess` accepts on the wire.
pub const DIRECT_INTERNET_ACCESS_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `Direction` accepts on the wire.
pub const DIRECTION_VALUES: &[&str] = &["Ascendants", "Both", "Descendants"];


/// The values `DomainStatus` accepts on the wire.
pub const DOMAIN_STATUS_VALUES: &[&str] = &["Delete_Failed", "Deleting", "Failed", "InService", "Pending", "Update_Failed", "Updating"];


/// The values `EdgePackagingJobStatus` accepts on the wire.
pub const EDGE_PACKAGING_JOB_STATUS_VALUES: &[&str] = &["COMPLETED", "FAILED", "INPROGRESS", "STARTING", "STOPPED", "STOPPING"];


/// The values `EdgePresetDeploymentStatus` accepts on the wire.
pub const EDGE_PRESET_DEPLOYMENT_STATUS_VALUES: &[&str] = &["COMPLETED", "FAILED"];


/// The values `EdgePresetDeploymentType` accepts on the wire.
pub const EDGE_PRESET_DEPLOYMENT_TYPE_VALUES: &[&str] = &["GreengrassV2Component"];


/// The values `EnabledOrDisabled` accepts on the wire.
pub const ENABLED_OR_DISABLED_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `EndpointConfigSortKey` accepts on the wire.
pub const ENDPOINT_CONFIG_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `EndpointSortKey` accepts on the wire.
pub const ENDPOINT_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `EndpointStatus` accepts on the wire.
pub const ENDPOINT_STATUS_VALUES: &[&str] = &["Creating", "Deleting", "Failed", "InService", "OutOfService", "RollingBack", "SystemUpdating", "UpdateRollbackFailed", "Updating"];


/// The values `EvaluationType` accepts on the wire.
pub const EVALUATION_TYPE_VALUES: &[&str] = &["BenchmarkEvaluation", "CustomScorerEvaluation", "LLMAJEvaluation"];


/// The values `EventSortBy` accepts on the wire.
pub const EVENT_SORT_BY_VALUES: &[&str] = &["EventTime"];


/// The values `ExecutionRoleIdentityConfig` accepts on the wire.
pub const EXECUTION_ROLE_IDENTITY_CONFIG_VALUES: &[&str] = &["DISABLED", "USER_PROFILE_NAME"];


/// The values `ExecutionRoleSessionNameMode` accepts on the wire.
pub const EXECUTION_ROLE_SESSION_NAME_MODE_VALUES: &[&str] = &["STATIC", "USER_IDENTITY"];


/// The values `ExecutionStatus` accepts on the wire.
pub const EXECUTION_STATUS_VALUES: &[&str] = &["Completed", "CompletedWithViolations", "Failed", "InProgress", "Pending", "Stopped", "Stopping"];


/// The values `ExtensionHealthIssueCode` accepts on the wire.
pub const EXTENSION_HEALTH_ISSUE_CODE_VALUES: &[&str] = &["AccessDenied", "ConfigurationConflict", "DependencyUnreachable", "ExtensionUnhealthy", "InternalFailure", "InvalidConfiguration", "Other", "ResourceNotFound"];


/// The values `ExtensionStatus` accepts on the wire.
pub const EXTENSION_STATUS_VALUES: &[&str] = &["Active", "CreateFailed", "Creating", "Degraded", "DeleteFailed", "Deleting", "UpdateFailed", "Updating"];


/// The values `FailureHandlingPolicy` accepts on the wire.
pub const FAILURE_HANDLING_POLICY_VALUES: &[&str] = &["DO_NOTHING", "ROLLBACK_ON_FAILURE"];


/// The values `FairShare` accepts on the wire.
pub const FAIR_SHARE_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `FeatureGroupSortBy` accepts on the wire.
pub const FEATURE_GROUP_SORT_BY_VALUES: &[&str] = &["CreationTime", "FeatureGroupStatus", "Name", "OfflineStoreStatus"];


/// The values `FeatureGroupSortOrder` accepts on the wire.
pub const FEATURE_GROUP_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `FeatureGroupStatus` accepts on the wire.
pub const FEATURE_GROUP_STATUS_VALUES: &[&str] = &["CreateFailed", "Created", "Creating", "DeleteFailed", "Deleting"];


/// The values `FeatureStatus` accepts on the wire.
pub const FEATURE_STATUS_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `FeatureType` accepts on the wire.
pub const FEATURE_TYPE_VALUES: &[&str] = &["Fractional", "Integral", "String"];


/// The values `FileSystemAccessMode` accepts on the wire.
pub const FILE_SYSTEM_ACCESS_MODE_VALUES: &[&str] = &["ro", "rw"];


/// The values `FileSystemType` accepts on the wire.
pub const FILE_SYSTEM_TYPE_VALUES: &[&str] = &["EFS", "FSxLustre"];


/// The values `FillingType` accepts on the wire.
pub const FILLING_TYPE_VALUES: &[&str] = &["backfill", "backfill_value", "frontfill", "frontfill_value", "futurefill", "futurefill_value", "middlefill", "middlefill_value"];


/// The values `FlatInvocations` accepts on the wire.
pub const FLAT_INVOCATIONS_VALUES: &[&str] = &["Continue", "Stop"];


/// The values `FlowDefinitionStatus` accepts on the wire.
pub const FLOW_DEFINITION_STATUS_VALUES: &[&str] = &["Active", "Deleting", "Failed", "Initializing"];


/// The values `ForEachStatus` accepts on the wire.
pub const FOR_EACH_STATUS_VALUES: &[&str] = &["Failed", "Stopped", "Succeeded"];


/// The values `Framework` accepts on the wire.
pub const FRAMEWORK_VALUES: &[&str] = &["DARKNET", "KERAS", "MXNET", "ONNX", "PYTORCH", "SKLEARN", "TENSORFLOW", "TFLITE", "XGBOOST"];


/// The values `GlobalInferenceGatewayFilterName` accepts on the wire.
pub const GLOBAL_INFERENCE_GATEWAY_FILTER_NAME_VALUES: &[&str] = &["Status"];


/// The values `GlobalInferenceGatewayMemberFilterName` accepts on the wire.
pub const GLOBAL_INFERENCE_GATEWAY_MEMBER_FILTER_NAME_VALUES: &[&str] = &["ClusterArn", "Status"];


/// The values `GlobalInferenceGatewayMemberStatus` accepts on the wire.
pub const GLOBAL_INFERENCE_GATEWAY_MEMBER_STATUS_VALUES: &[&str] = &["ACTIVE", "ADDING", "FAILED", "REMOVING"];


/// The values `GlobalInferenceGatewayStatus` accepts on the wire.
pub const GLOBAL_INFERENCE_GATEWAY_STATUS_VALUES: &[&str] = &["ACTIVE", "CREATING", "DELETING", "FAILED", "UPDATING"];


/// The values `HomeEfsFileSystemCreation` accepts on the wire.
pub const HOME_EFS_FILE_SYSTEM_CREATION_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `HostMetricLevel` accepts on the wire.
pub const HOST_METRIC_LEVEL_VALUES: &[&str] = &["ADVANCED", "BASIC", "DISABLED"];


/// The values `HubContentSortBy` accepts on the wire.
pub const HUB_CONTENT_SORT_BY_VALUES: &[&str] = &["CreationTime", "HubContentName", "HubContentStatus"];


/// The values `HubContentStatus` accepts on the wire.
pub const HUB_CONTENT_STATUS_VALUES: &[&str] = &["Available", "DeleteFailed", "Deleting", "ImportFailed", "Importing", "PendingDelete", "PendingImport"];


/// The values `HubContentSupportStatus` accepts on the wire.
pub const HUB_CONTENT_SUPPORT_STATUS_VALUES: &[&str] = &["Deprecated", "Restricted", "Supported"];


/// The values `HubContentType` accepts on the wire.
pub const HUB_CONTENT_TYPE_VALUES: &[&str] = &["DataSet", "JsonDoc", "Model", "ModelReference", "Notebook"];


/// The values `HubSortBy` accepts on the wire.
pub const HUB_SORT_BY_VALUES: &[&str] = &["AccountIdOwner", "CreationTime", "HubName", "HubStatus"];


/// The values `HubStatus` accepts on the wire.
pub const HUB_STATUS_VALUES: &[&str] = &["CreateFailed", "Creating", "DeleteFailed", "Deleting", "InService", "UpdateFailed", "Updating"];


/// The values `HumanTaskUiStatus` accepts on the wire.
pub const HUMAN_TASK_UI_STATUS_VALUES: &[&str] = &["Active", "Deleting"];


/// The values `HyperParameterScalingType` accepts on the wire.
pub const HYPER_PARAMETER_SCALING_TYPE_VALUES: &[&str] = &["Auto", "Linear", "Logarithmic", "ReverseLogarithmic"];


/// The values `HyperParameterTuningAllocationStrategy` accepts on the wire.
pub const HYPER_PARAMETER_TUNING_ALLOCATION_STRATEGY_VALUES: &[&str] = &["Prioritized"];


/// The values `HyperParameterTuningJobObjectiveType` accepts on the wire.
pub const HYPER_PARAMETER_TUNING_JOB_OBJECTIVE_TYPE_VALUES: &[&str] = &["Maximize", "Minimize"];


/// The values `HyperParameterTuningJobSortByOptions` accepts on the wire.
pub const HYPER_PARAMETER_TUNING_JOB_SORT_BY_OPTIONS_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `HyperParameterTuningJobStatus` accepts on the wire.
pub const HYPER_PARAMETER_TUNING_JOB_STATUS_VALUES: &[&str] = &["Completed", "DeleteFailed", "Deleting", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `HyperParameterTuningJobStrategyType` accepts on the wire.
pub const HYPER_PARAMETER_TUNING_JOB_STRATEGY_TYPE_VALUES: &[&str] = &["Bayesian", "Grid", "Hyperband", "Random"];


/// The values `HyperParameterTuningJobWarmStartType` accepts on the wire.
pub const HYPER_PARAMETER_TUNING_JOB_WARM_START_TYPE_VALUES: &[&str] = &["IdenticalDataAndAlgorithm", "TransferLearning"];


/// The values `IPAddressType` accepts on the wire.
pub const I_P_ADDRESS_TYPE_VALUES: &[&str] = &["dualstack", "ipv4"];


/// The values `IdleResourceSharing` accepts on the wire.
pub const IDLE_RESOURCE_SHARING_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `ImageSortBy` accepts on the wire.
pub const IMAGE_SORT_BY_VALUES: &[&str] = &["CREATION_TIME", "IMAGE_NAME", "LAST_MODIFIED_TIME"];


/// The values `ImageSortOrder` accepts on the wire.
pub const IMAGE_SORT_ORDER_VALUES: &[&str] = &["ASCENDING", "DESCENDING"];


/// The values `ImageStatus` accepts on the wire.
pub const IMAGE_STATUS_VALUES: &[&str] = &["CREATED", "CREATE_FAILED", "CREATING", "DELETE_FAILED", "DELETING", "UPDATE_FAILED", "UPDATING"];


/// The values `ImageVersionSortBy` accepts on the wire.
pub const IMAGE_VERSION_SORT_BY_VALUES: &[&str] = &["CREATION_TIME", "LAST_MODIFIED_TIME", "VERSION"];


/// The values `ImageVersionSortOrder` accepts on the wire.
pub const IMAGE_VERSION_SORT_ORDER_VALUES: &[&str] = &["ASCENDING", "DESCENDING"];


/// The values `ImageVersionStatus` accepts on the wire.
pub const IMAGE_VERSION_STATUS_VALUES: &[&str] = &["CREATED", "CREATE_FAILED", "CREATING", "DELETE_FAILED", "DELETING"];


/// The values `IncludedData` accepts on the wire.
pub const INCLUDED_DATA_VALUES: &[&str] = &["AllData", "MetadataOnly"];


/// The values `InferenceComponentCapacitySizeType` accepts on the wire.
pub const INFERENCE_COMPONENT_CAPACITY_SIZE_TYPE_VALUES: &[&str] = &["CAPACITY_PERCENT", "COPY_COUNT"];


/// The values `InferenceComponentPlacementStrategy` accepts on the wire.
pub const INFERENCE_COMPONENT_PLACEMENT_STRATEGY_VALUES: &[&str] = &["BINPACK", "SPREAD"];


/// The values `InferenceComponentSortKey` accepts on the wire.
pub const INFERENCE_COMPONENT_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `InferenceComponentStatus` accepts on the wire.
pub const INFERENCE_COMPONENT_STATUS_VALUES: &[&str] = &["Creating", "Deleting", "Failed", "InService", "Updating"];


/// The values `InferenceExecutionMode` accepts on the wire.
pub const INFERENCE_EXECUTION_MODE_VALUES: &[&str] = &["Direct", "Serial"];


/// The values `InferenceExperimentStatus` accepts on the wire.
pub const INFERENCE_EXPERIMENT_STATUS_VALUES: &[&str] = &["Cancelled", "Completed", "Created", "Creating", "Running", "Starting", "Stopping", "Updating"];


/// The values `InferenceExperimentStopDesiredState` accepts on the wire.
pub const INFERENCE_EXPERIMENT_STOP_DESIRED_STATE_VALUES: &[&str] = &["Cancelled", "Completed"];


/// The values `InferenceExperimentType` accepts on the wire.
pub const INFERENCE_EXPERIMENT_TYPE_VALUES: &[&str] = &["ShadowMode"];


/// The values `InferenceRouterRoutingPreference` accepts on the wire.
pub const INFERENCE_ROUTER_ROUTING_PREFERENCE_VALUES: &[&str] = &["InstancePoolOrder", "LocalRegionFirst"];


/// The values `InferenceRouterStatus` accepts on the wire.
pub const INFERENCE_ROUTER_STATUS_VALUES: &[&str] = &["Creating", "Deleting", "Failed", "InService", "Updating"];


/// The values `InputMode` accepts on the wire.
pub const INPUT_MODE_VALUES: &[&str] = &["File", "Pipe"];


/// The values `InstanceGroupStatus` accepts on the wire.
pub const INSTANCE_GROUP_STATUS_VALUES: &[&str] = &["Creating", "Degraded", "Deleting", "Failed", "InService", "SystemUpdating", "Updating"];


/// The values `InstanceType` accepts on the wire.
pub const INSTANCE_TYPE_VALUES: &[&str] = &["ml.c4.2xlarge", "ml.c4.4xlarge", "ml.c4.8xlarge", "ml.c4.xlarge", "ml.c5.18xlarge", "ml.c5.2xlarge", "ml.c5.4xlarge", "ml.c5.9xlarge", "ml.c5.xlarge", "ml.c5d.18xlarge", "ml.c5d.2xlarge", "ml.c5d.4xlarge", "ml.c5d.9xlarge", "ml.c5d.xlarge", "ml.c6i.12xlarge", "ml.c6i.16xlarge", "ml.c6i.24xlarge", "ml.c6i.2xlarge", "ml.c6i.32xlarge", "ml.c6i.4xlarge", "ml.c6i.8xlarge", "ml.c6i.large", "ml.c6i.xlarge", "ml.c6id.12xlarge", "ml.c6id.16xlarge", "ml.c6id.24xlarge", "ml.c6id.2xlarge", "ml.c6id.32xlarge", "ml.c6id.4xlarge", "ml.c6id.8xlarge", "ml.c6id.large", "ml.c6id.xlarge", "ml.c7i.12xlarge", "ml.c7i.16xlarge", "ml.c7i.24xlarge", "ml.c7i.2xlarge", "ml.c7i.48xlarge", "ml.c7i.4xlarge", "ml.c7i.8xlarge", "ml.c7i.large", "ml.c7i.xlarge", "ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.inf1.24xlarge", "ml.inf1.2xlarge", "ml.inf1.6xlarge", "ml.inf1.xlarge", "ml.inf2.24xlarge", "ml.inf2.48xlarge", "ml.inf2.8xlarge", "ml.inf2.xlarge", "ml.m4.10xlarge", "ml.m4.16xlarge", "ml.m4.2xlarge", "ml.m4.4xlarge", "ml.m4.xlarge", "ml.m5.12xlarge", "ml.m5.24xlarge", "ml.m5.2xlarge", "ml.m5.4xlarge", "ml.m5.xlarge", "ml.m5d.12xlarge", "ml.m5d.16xlarge", "ml.m5d.24xlarge", "ml.m5d.2xlarge", "ml.m5d.4xlarge", "ml.m5d.8xlarge", "ml.m5d.large", "ml.m5d.xlarge", "ml.m6i.12xlarge", "ml.m6i.16xlarge", "ml.m6i.24xlarge", "ml.m6i.2xlarge", "ml.m6i.32xlarge", "ml.m6i.4xlarge", "ml.m6i.8xlarge", "ml.m6i.large", "ml.m6i.xlarge", "ml.m6id.12xlarge", "ml.m6id.16xlarge", "ml.m6id.24xlarge", "ml.m6id.2xlarge", "ml.m6id.32xlarge", "ml.m6id.4xlarge", "ml.m6id.8xlarge", "ml.m6id.large", "ml.m6id.xlarge", "ml.m7i.12xlarge", "ml.m7i.16xlarge", "ml.m7i.24xlarge", "ml.m7i.2xlarge", "ml.m7i.48xlarge", "ml.m7i.4xlarge", "ml.m7i.8xlarge", "ml.m7i.large", "ml.m7i.xlarge", "ml.p2.16xlarge", "ml.p2.8xlarge", "ml.p2.xlarge", "ml.p3.16xlarge", "ml.p3.2xlarge", "ml.p3.8xlarge", "ml.p3dn.24xlarge", "ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5.4xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge", "ml.r5.12xlarge", "ml.r5.16xlarge", "ml.r5.24xlarge", "ml.r5.2xlarge", "ml.r5.4xlarge", "ml.r5.8xlarge", "ml.r5.large", "ml.r5.xlarge", "ml.r6i.12xlarge", "ml.r6i.16xlarge", "ml.r6i.24xlarge", "ml.r6i.2xlarge", "ml.r6i.32xlarge", "ml.r6i.4xlarge", "ml.r6i.8xlarge", "ml.r6i.large", "ml.r6i.xlarge", "ml.r6id.12xlarge", "ml.r6id.16xlarge", "ml.r6id.24xlarge", "ml.r6id.2xlarge", "ml.r6id.32xlarge", "ml.r6id.4xlarge", "ml.r6id.8xlarge", "ml.r6id.large", "ml.r6id.xlarge", "ml.r7i.12xlarge", "ml.r7i.16xlarge", "ml.r7i.24xlarge", "ml.r7i.2xlarge", "ml.r7i.48xlarge", "ml.r7i.4xlarge", "ml.r7i.8xlarge", "ml.r7i.large", "ml.r7i.xlarge", "ml.t2.2xlarge", "ml.t2.large", "ml.t2.medium", "ml.t2.xlarge", "ml.t3.2xlarge", "ml.t3.large", "ml.t3.medium", "ml.t3.xlarge", "ml.trn1.2xlarge", "ml.trn1.32xlarge", "ml.trn1n.32xlarge"];


/// The values `IsTrackingServerActive` accepts on the wire.
pub const IS_TRACKING_SERVER_ACTIVE_VALUES: &[&str] = &["Active", "Inactive"];


/// The values `JobCategory` accepts on the wire.
pub const JOB_CATEGORY_VALUES: &[&str] = &["AgentRFT", "AgentRFTEvaluation", "DataQualityEvaluation", "DataTransformation", "GapAnalysis", "GenAIEvaluation", "SyntheticDataGeneration"];


/// The values `JobSecondaryStatus` accepts on the wire.
pub const JOB_SECONDARY_STATUS_VALUES: &[&str] = &["Completed", "DeleteFailed", "Deleting", "Downloading", "Evaluating", "Executing", "Failed", "Finalizing", "Generating", "Interrupted", "MaxRuntimeExceeded", "PartialGeneration", "Pending", "Preparing", "Publishing", "Restarting", "Starting", "Stopped", "Stopping", "Training", "Transforming", "Uploading", "Validating"];


/// The values `JobStatus` accepts on the wire.
pub const JOB_STATUS_VALUES: &[&str] = &["Completed", "DeleteFailed", "Deleting", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `JobType` accepts on the wire.
pub const JOB_TYPE_VALUES: &[&str] = &["INFERENCE", "NOTEBOOK_KERNEL", "TRAINING"];


/// The values `JoinSource` accepts on the wire.
pub const JOIN_SOURCE_VALUES: &[&str] = &["Input", "None"];


/// The values `LabelingJobStatus` accepts on the wire.
pub const LABELING_JOB_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Initializing", "Stopped", "Stopping"];


/// The values `LastUpdateStatusValue` accepts on the wire.
pub const LAST_UPDATE_STATUS_VALUE_VALUES: &[&str] = &["Failed", "InProgress", "Successful"];


/// The values `LeaderboardCandidateProducer` accepts on the wire.
pub const LEADERBOARD_CANDIDATE_PRODUCER_VALUES: &[&str] = &["EXTERNAL", "MLFLOW"];


/// The values `LeaderboardSortBy` accepts on the wire.
pub const LEADERBOARD_SORT_BY_VALUES: &[&str] = &["CREATION_TIME", "METRIC"];


/// The values `LeaderboardSortOrder` accepts on the wire.
pub const LEADERBOARD_SORT_ORDER_VALUES: &[&str] = &["ASCENDING", "DESCENDING"];


/// The values `LeaderboardType` accepts on the wire.
pub const LEADERBOARD_TYPE_VALUES: &[&str] = &["CUSTOMER_MODEL"];


/// The values `LifecycleManagement` accepts on the wire.
pub const LIFECYCLE_MANAGEMENT_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `LineageType` accepts on the wire.
pub const LINEAGE_TYPE_VALUES: &[&str] = &["Action", "Artifact", "Context", "TrialComponent"];


/// The values `ListAIBenchmarkJobsSortBy` accepts on the wire.
pub const LIST_A_I_BENCHMARK_JOBS_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `ListAIRecommendationJobsSortBy` accepts on the wire.
pub const LIST_A_I_RECOMMENDATION_JOBS_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `ListAIWorkloadConfigsSortBy` accepts on the wire.
pub const LIST_A_I_WORKLOAD_CONFIGS_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `ListCompilationJobsSortBy` accepts on the wire.
pub const LIST_COMPILATION_JOBS_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `ListDeviceFleetsSortBy` accepts on the wire.
pub const LIST_DEVICE_FLEETS_SORT_BY_VALUES: &[&str] = &["CREATION_TIME", "LAST_MODIFIED_TIME", "NAME"];


/// The values `ListEdgeDeploymentPlansSortBy` accepts on the wire.
pub const LIST_EDGE_DEPLOYMENT_PLANS_SORT_BY_VALUES: &[&str] = &["CREATION_TIME", "DEVICE_FLEET_NAME", "LAST_MODIFIED_TIME", "NAME"];


/// The values `ListEdgePackagingJobsSortBy` accepts on the wire.
pub const LIST_EDGE_PACKAGING_JOBS_SORT_BY_VALUES: &[&str] = &["CREATION_TIME", "LAST_MODIFIED_TIME", "MODEL_NAME", "NAME", "STATUS"];


/// The values `ListInferenceRecommendationsJobsSortBy` accepts on the wire.
pub const LIST_INFERENCE_RECOMMENDATIONS_JOBS_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `ListLabelingJobsForWorkteamSortByOptions` accepts on the wire.
pub const LIST_LABELING_JOBS_FOR_WORKTEAM_SORT_BY_OPTIONS_VALUES: &[&str] = &["CreationTime"];


/// The values `ListOptimizationJobsSortBy` accepts on the wire.
pub const LIST_OPTIMIZATION_JOBS_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `ListWorkforcesSortByOptions` accepts on the wire.
pub const LIST_WORKFORCES_SORT_BY_OPTIONS_VALUES: &[&str] = &["CreateDate", "Name"];


/// The values `ListWorkteamsSortByOptions` accepts on the wire.
pub const LIST_WORKTEAMS_SORT_BY_OPTIONS_VALUES: &[&str] = &["CreateDate", "Name"];


/// The values `MIGProfileType` accepts on the wire.
pub const M_I_G_PROFILE_TYPE_VALUES: &[&str] = &["mig-1g.10gb", "mig-1g.18gb", "mig-1g.20gb", "mig-1g.23gb", "mig-1g.35gb", "mig-1g.45gb", "mig-1g.47gb", "mig-1g.5gb", "mig-2g.10gb", "mig-2g.20gb", "mig-2g.35gb", "mig-2g.45gb", "mig-2g.47gb", "mig-3g.20gb", "mig-3g.40gb", "mig-3g.71gb", "mig-3g.90gb", "mig-3g.93gb", "mig-4g.20gb", "mig-4g.40gb", "mig-4g.71gb", "mig-4g.90gb", "mig-4g.93gb", "mig-7g.141gb", "mig-7g.180gb", "mig-7g.186gb", "mig-7g.40gb", "mig-7g.80gb"];


/// The values `MaintenanceStatus` accepts on the wire.
pub const MAINTENANCE_STATUS_VALUES: &[&str] = &["MaintenanceComplete", "MaintenanceFailed", "MaintenanceInProgress"];


/// The values `ManagedInstanceScalingScaleInStrategy` accepts on the wire.
pub const MANAGED_INSTANCE_SCALING_SCALE_IN_STRATEGY_VALUES: &[&str] = &["CONSOLIDATION", "IDLE_RELEASE"];


/// The values `ManagedInstanceScalingStatus` accepts on the wire.
pub const MANAGED_INSTANCE_SCALING_STATUS_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `ManagedStorageType` accepts on the wire.
pub const MANAGED_STORAGE_TYPE_VALUES: &[&str] = &["Restricted"];


/// The values `MetricSetSource` accepts on the wire.
pub const METRIC_SET_SOURCE_VALUES: &[&str] = &["Test", "Train", "Validation"];


/// The values `MlTools` accepts on the wire.
pub const ML_TOOLS_VALUES: &[&str] = &["AutoMl", "Comet", "DataWrangler", "Datasets", "DeepchecksLLMEvaluation", "EmrClusters", "Endpoints", "Evaluators", "Experiments", "FeatureStore", "Fiddler", "HyperPodClusters", "InferenceOptimization", "InferenceRecommender", "JumpStart", "LakeraGuard", "ModelEvaluation", "Models", "Optimizer", "PerformanceEvaluation", "Pipelines", "Projects", "RunningInstances", "Training"];


/// The values `MlflowAppStatus` accepts on the wire.
pub const MLFLOW_APP_STATUS_VALUES: &[&str] = &["CreateFailed", "Created", "Creating", "DeleteFailed", "Deleted", "Deleting", "UpdateFailed", "Updated", "Updating"];


/// The values `ModelApprovalStatus` accepts on the wire.
pub const MODEL_APPROVAL_STATUS_VALUES: &[&str] = &["Approved", "PendingManualApproval", "Rejected"];


/// The values `ModelCacheSetting` accepts on the wire.
pub const MODEL_CACHE_SETTING_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `ModelCardExportJobSortBy` accepts on the wire.
pub const MODEL_CARD_EXPORT_JOB_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `ModelCardExportJobSortOrder` accepts on the wire.
pub const MODEL_CARD_EXPORT_JOB_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `ModelCardExportJobStatus` accepts on the wire.
pub const MODEL_CARD_EXPORT_JOB_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress"];


/// The values `ModelCardProcessingStatus` accepts on the wire.
pub const MODEL_CARD_PROCESSING_STATUS_VALUES: &[&str] = &["ContentDeleted", "DeleteCompleted", "DeleteFailed", "DeleteInProgress", "DeletePending", "ExportJobsDeleted"];


/// The values `ModelCardSortBy` accepts on the wire.
pub const MODEL_CARD_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `ModelCardSortOrder` accepts on the wire.
pub const MODEL_CARD_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `ModelCardStatus` accepts on the wire.
pub const MODEL_CARD_STATUS_VALUES: &[&str] = &["Approved", "Archived", "Draft", "PendingReview"];


/// The values `ModelCardVersionSortBy` accepts on the wire.
pub const MODEL_CARD_VERSION_SORT_BY_VALUES: &[&str] = &["Version"];


/// The values `ModelCompressionType` accepts on the wire.
pub const MODEL_COMPRESSION_TYPE_VALUES: &[&str] = &["Gzip", "None"];


/// The values `ModelInfrastructureType` accepts on the wire.
pub const MODEL_INFRASTRUCTURE_TYPE_VALUES: &[&str] = &["RealTimeInference"];


/// The values `ModelMetadataFilterType` accepts on the wire.
pub const MODEL_METADATA_FILTER_TYPE_VALUES: &[&str] = &["Domain", "Framework", "FrameworkVersion", "Task"];


/// The values `ModelMonitorConfigStatus` accepts on the wire.
pub const MODEL_MONITOR_CONFIG_STATUS_VALUES: &[&str] = &["Active", "Creating", "DeleteFailed", "Deleting", "Failed", "Inactive", "Updating"];


/// The values `ModelMonitorExecutionReasonCode` accepts on the wire.
pub const MODEL_MONITOR_EXECUTION_REASON_CODE_VALUES: &[&str] = &["AllUnevaluable", "MostlyUnparsable", "NoTraffic", "NoUsableSpans", "SamplingExcludedAll", "SpansMissingTraceId", "TraceFormatNotSupported", "TracesIncomplete"];


/// The values `ModelMonitorExecutionStatus` accepts on the wire.
pub const MODEL_MONITOR_EXECUTION_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Pending", "Stopped", "Stopping"];


/// The values `ModelMonitorTargetType` accepts on the wire.
pub const MODEL_MONITOR_TARGET_TYPE_VALUES: &[&str] = &["BedrockModel", "SageMakerEndpoint"];


/// The values `ModelPackageGroupSortBy` accepts on the wire.
pub const MODEL_PACKAGE_GROUP_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `ModelPackageGroupStatus` accepts on the wire.
pub const MODEL_PACKAGE_GROUP_STATUS_VALUES: &[&str] = &["Completed", "DeleteFailed", "Deleting", "Failed", "InProgress", "Pending"];


/// The values `ModelPackageRegistrationType` accepts on the wire.
pub const MODEL_PACKAGE_REGISTRATION_TYPE_VALUES: &[&str] = &["Logged", "Registered"];


/// The values `ModelPackageSortBy` accepts on the wire.
pub const MODEL_PACKAGE_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `ModelPackageStatus` accepts on the wire.
pub const MODEL_PACKAGE_STATUS_VALUES: &[&str] = &["Completed", "Deleting", "Failed", "InProgress", "Pending"];


/// The values `ModelPackageType` accepts on the wire.
pub const MODEL_PACKAGE_TYPE_VALUES: &[&str] = &["Both", "Unversioned", "Versioned"];


/// The values `ModelRegistrationMode` accepts on the wire.
pub const MODEL_REGISTRATION_MODE_VALUES: &[&str] = &["AutoModelRegistrationDisabled", "AutoModelRegistrationEnabled"];


/// The values `ModelSortKey` accepts on the wire.
pub const MODEL_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `ModelSpeculativeDecodingS3DataType` accepts on the wire.
pub const MODEL_SPECULATIVE_DECODING_S3_DATA_TYPE_VALUES: &[&str] = &["ManifestFile", "S3Prefix"];


/// The values `ModelSpeculativeDecodingTechnique` accepts on the wire.
pub const MODEL_SPECULATIVE_DECODING_TECHNIQUE_VALUES: &[&str] = &["EAGLE"];


/// The values `ModelVariantAction` accepts on the wire.
pub const MODEL_VARIANT_ACTION_VALUES: &[&str] = &["Promote", "Remove", "Retain"];


/// The values `ModelVariantStatus` accepts on the wire.
pub const MODEL_VARIANT_STATUS_VALUES: &[&str] = &["Creating", "Deleted", "Deleting", "InService", "Updating"];


/// The values `MonitoringAlertHistorySortKey` accepts on the wire.
pub const MONITORING_ALERT_HISTORY_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Status"];


/// The values `MonitoringAlertStatus` accepts on the wire.
pub const MONITORING_ALERT_STATUS_VALUES: &[&str] = &["InAlert", "OK"];


/// The values `MonitoringExecutionSortKey` accepts on the wire.
pub const MONITORING_EXECUTION_SORT_KEY_VALUES: &[&str] = &["CreationTime", "ScheduledTime", "Status"];


/// The values `MonitoringJobDefinitionSortKey` accepts on the wire.
pub const MONITORING_JOB_DEFINITION_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `MonitoringProblemType` accepts on the wire.
pub const MONITORING_PROBLEM_TYPE_VALUES: &[&str] = &["BinaryClassification", "MulticlassClassification", "Regression"];


/// The values `MonitoringScheduleSortKey` accepts on the wire.
pub const MONITORING_SCHEDULE_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `MonitoringType` accepts on the wire.
pub const MONITORING_TYPE_VALUES: &[&str] = &["DataQuality", "ModelBias", "ModelExplainability", "ModelQuality"];


/// The values `MoveClusterNodesErrorCode` accepts on the wire.
pub const MOVE_CLUSTER_NODES_ERROR_CODE_VALUES: &[&str] = &["InvalidNodeStatus", "NodeIdInUse", "NodeIdNotFound", "NodeInstanceTypeMismatch"];


/// The values `NcclMetricLevel` accepts on the wire.
pub const NCCL_METRIC_LEVEL_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `NetworkMetricLevel` accepts on the wire.
pub const NETWORK_METRIC_LEVEL_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `NodeUnavailabilityType` accepts on the wire.
pub const NODE_UNAVAILABILITY_TYPE_VALUES: &[&str] = &["CAPACITY_PERCENTAGE", "INSTANCE_COUNT"];


/// The values `NotebookInstanceAcceleratorType` accepts on the wire.
pub const NOTEBOOK_INSTANCE_ACCELERATOR_TYPE_VALUES: &[&str] = &["ml.eia1.large", "ml.eia1.medium", "ml.eia1.xlarge", "ml.eia2.large", "ml.eia2.medium", "ml.eia2.xlarge"];


/// The values `NotebookInstanceLifecycleConfigSortKey` accepts on the wire.
pub const NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG_SORT_KEY_VALUES: &[&str] = &["CreationTime", "LastModifiedTime", "Name"];


/// The values `NotebookInstanceLifecycleConfigSortOrder` accepts on the wire.
pub const NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `NotebookInstanceSortKey` accepts on the wire.
pub const NOTEBOOK_INSTANCE_SORT_KEY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `NotebookInstanceSortOrder` accepts on the wire.
pub const NOTEBOOK_INSTANCE_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `NotebookInstanceStatus` accepts on the wire.
pub const NOTEBOOK_INSTANCE_STATUS_VALUES: &[&str] = &["Deleting", "Failed", "InMaintenance", "InService", "Pending", "PendingMaintenance", "Stopped", "Stopping", "Updating"];


/// The values `NotebookOutputOption` accepts on the wire.
pub const NOTEBOOK_OUTPUT_OPTION_VALUES: &[&str] = &["Allowed", "Disabled"];


/// The values `ObjectiveStatus` accepts on the wire.
pub const OBJECTIVE_STATUS_VALUES: &[&str] = &["Failed", "Pending", "Succeeded"];


/// The values `OfflineStoreStatusValue` accepts on the wire.
pub const OFFLINE_STORE_STATUS_VALUE_VALUES: &[&str] = &["Active", "Blocked", "Disabled"];


/// The values `Operator` accepts on the wire.
pub const OPERATOR_VALUES: &[&str] = &["Contains", "Equals", "Exists", "GreaterThan", "GreaterThanOrEqualTo", "In", "LessThan", "LessThanOrEqualTo", "NotEquals", "NotExists"];


/// The values `OptimizationJobDeploymentInstanceType` accepts on the wire.
pub const OPTIMIZATION_JOB_DEPLOYMENT_INSTANCE_TYPE_VALUES: &[&str] = &["ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.inf2.24xlarge", "ml.inf2.48xlarge", "ml.inf2.8xlarge", "ml.inf2.xlarge", "ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5e.48xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge", "ml.trn1.2xlarge", "ml.trn1.32xlarge", "ml.trn1n.32xlarge"];


/// The values `OptimizationJobStatus` accepts on the wire.
pub const OPTIMIZATION_JOB_STATUS_VALUES: &[&str] = &["COMPLETED", "FAILED", "INPROGRESS", "STARTING", "STOPPED", "STOPPING"];


/// The values `OrderKey` accepts on the wire.
pub const ORDER_KEY_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `OutputCompressionType` accepts on the wire.
pub const OUTPUT_COMPRESSION_TYPE_VALUES: &[&str] = &["GZIP", "NONE"];


/// The values `ParameterType` accepts on the wire.
pub const PARAMETER_TYPE_VALUES: &[&str] = &["Categorical", "Continuous", "FreeText", "Integer"];


/// The values `PartnerAppAuthType` accepts on the wire.
pub const PARTNER_APP_AUTH_TYPE_VALUES: &[&str] = &["IAM", "IDC"];


/// The values `PartnerAppStatus` accepts on the wire.
pub const PARTNER_APP_STATUS_VALUES: &[&str] = &["Available", "Creating", "Deleted", "Deleting", "Failed", "UpdateFailed", "Updating"];


/// The values `PartnerAppType` accepts on the wire.
pub const PARTNER_APP_TYPE_VALUES: &[&str] = &["comet", "deepchecks-llm-evaluation", "fiddler", "lakera-guard"];


/// The values `Peft` accepts on the wire.
pub const PEFT_VALUES: &[&str] = &["LORA"];


/// The values `PipelineExecutionStatus` accepts on the wire.
pub const PIPELINE_EXECUTION_STATUS_VALUES: &[&str] = &["CompletedWithFailures", "Executing", "Failed", "Stopped", "Stopping", "Succeeded"];


/// The values `PipelineManagedBy` accepts on the wire.
pub const PIPELINE_MANAGED_BY_VALUES: &[&str] = &["AWS", "CUSTOMER"];


/// The values `PipelineStatus` accepts on the wire.
pub const PIPELINE_STATUS_VALUES: &[&str] = &["Active", "Deleting"];


/// The values `PreemptTeamTasks` accepts on the wire.
pub const PREEMPT_TEAM_TASKS_VALUES: &[&str] = &["LowerPriority", "Never"];


/// The values `ProblemType` accepts on the wire.
pub const PROBLEM_TYPE_VALUES: &[&str] = &["BinaryClassification", "MulticlassClassification", "Regression"];


/// The values `ProcessingInstanceType` accepts on the wire.
pub const PROCESSING_INSTANCE_TYPE_VALUES: &[&str] = &["ml.c4.2xlarge", "ml.c4.4xlarge", "ml.c4.8xlarge", "ml.c4.xlarge", "ml.c5.18xlarge", "ml.c5.2xlarge", "ml.c5.4xlarge", "ml.c5.9xlarge", "ml.c5.xlarge", "ml.c6i.12xlarge", "ml.c6i.16xlarge", "ml.c6i.24xlarge", "ml.c6i.2xlarge", "ml.c6i.32xlarge", "ml.c6i.4xlarge", "ml.c6i.8xlarge", "ml.c6i.xlarge", "ml.c7i-flex.12xlarge", "ml.c7i-flex.16xlarge", "ml.c7i-flex.2xlarge", "ml.c7i-flex.4xlarge", "ml.c7i-flex.8xlarge", "ml.c7i-flex.xlarge", "ml.c7i.12xlarge", "ml.c7i.16xlarge", "ml.c7i.24xlarge", "ml.c7i.2xlarge", "ml.c7i.48xlarge", "ml.c7i.4xlarge", "ml.c7i.8xlarge", "ml.c7i.large", "ml.c7i.xlarge", "ml.c8i-flex.12xlarge", "ml.c8i-flex.16xlarge", "ml.c8i-flex.2xlarge", "ml.c8i-flex.4xlarge", "ml.c8i-flex.8xlarge", "ml.c8i-flex.xlarge", "ml.c8i.12xlarge", "ml.c8i.16xlarge", "ml.c8i.24xlarge", "ml.c8i.2xlarge", "ml.c8i.32xlarge", "ml.c8i.48xlarge", "ml.c8i.4xlarge", "ml.c8i.8xlarge", "ml.c8i.96xlarge", "ml.c8i.xlarge", "ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.m4.10xlarge", "ml.m4.16xlarge", "ml.m4.2xlarge", "ml.m4.4xlarge", "ml.m4.xlarge", "ml.m5.12xlarge", "ml.m5.24xlarge", "ml.m5.2xlarge", "ml.m5.4xlarge", "ml.m5.large", "ml.m5.xlarge", "ml.m6i.12xlarge", "ml.m6i.16xlarge", "ml.m6i.24xlarge", "ml.m6i.2xlarge", "ml.m6i.32xlarge", "ml.m6i.4xlarge", "ml.m6i.8xlarge", "ml.m6i.large", "ml.m6i.xlarge", "ml.m7i-flex.12xlarge", "ml.m7i-flex.16xlarge", "ml.m7i-flex.2xlarge", "ml.m7i-flex.4xlarge", "ml.m7i-flex.8xlarge", "ml.m7i-flex.large", "ml.m7i-flex.xlarge", "ml.m7i.12xlarge", "ml.m7i.16xlarge", "ml.m7i.24xlarge", "ml.m7i.2xlarge", "ml.m7i.48xlarge", "ml.m7i.4xlarge", "ml.m7i.8xlarge", "ml.m7i.large", "ml.m7i.xlarge", "ml.m8i-flex.12xlarge", "ml.m8i-flex.16xlarge", "ml.m8i-flex.2xlarge", "ml.m8i-flex.4xlarge", "ml.m8i-flex.8xlarge", "ml.m8i-flex.large", "ml.m8i-flex.xlarge", "ml.m8i.12xlarge", "ml.m8i.16xlarge", "ml.m8i.24xlarge", "ml.m8i.2xlarge", "ml.m8i.32xlarge", "ml.m8i.48xlarge", "ml.m8i.4xlarge", "ml.m8i.8xlarge", "ml.m8i.96xlarge", "ml.m8i.large", "ml.m8i.xlarge", "ml.p2.16xlarge", "ml.p2.8xlarge", "ml.p2.xlarge", "ml.p3.16xlarge", "ml.p3.2xlarge", "ml.p3.8xlarge", "ml.p5.4xlarge", "ml.r5.12xlarge", "ml.r5.16xlarge", "ml.r5.24xlarge", "ml.r5.2xlarge", "ml.r5.4xlarge", "ml.r5.8xlarge", "ml.r5.large", "ml.r5.xlarge", "ml.r5d.12xlarge", "ml.r5d.16xlarge", "ml.r5d.24xlarge", "ml.r5d.2xlarge", "ml.r5d.4xlarge", "ml.r5d.8xlarge", "ml.r5d.large", "ml.r5d.xlarge", "ml.r6i.12xlarge", "ml.r6i.16xlarge", "ml.r6i.24xlarge", "ml.r6i.2xlarge", "ml.r6i.32xlarge", "ml.r6i.4xlarge", "ml.r6i.8xlarge", "ml.r6i.large", "ml.r6i.xlarge", "ml.r7i.12xlarge", "ml.r7i.16xlarge", "ml.r7i.24xlarge", "ml.r7i.2xlarge", "ml.r7i.48xlarge", "ml.r7i.4xlarge", "ml.r7i.8xlarge", "ml.r7i.large", "ml.r7i.xlarge", "ml.r8i-flex.12xlarge", "ml.r8i-flex.16xlarge", "ml.r8i-flex.2xlarge", "ml.r8i-flex.4xlarge", "ml.r8i-flex.8xlarge", "ml.r8i-flex.large", "ml.r8i-flex.xlarge", "ml.r8i.12xlarge", "ml.r8i.16xlarge", "ml.r8i.24xlarge", "ml.r8i.2xlarge", "ml.r8i.32xlarge", "ml.r8i.48xlarge", "ml.r8i.4xlarge", "ml.r8i.8xlarge", "ml.r8i.96xlarge", "ml.r8i.large", "ml.r8i.xlarge", "ml.t3.2xlarge", "ml.t3.large", "ml.t3.medium", "ml.t3.xlarge"];


/// The values `ProcessingJobStatus` accepts on the wire.
pub const PROCESSING_JOB_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `ProcessingS3CompressionType` accepts on the wire.
pub const PROCESSING_S3_COMPRESSION_TYPE_VALUES: &[&str] = &["Gzip", "None"];


/// The values `ProcessingS3DataDistributionType` accepts on the wire.
pub const PROCESSING_S3_DATA_DISTRIBUTION_TYPE_VALUES: &[&str] = &["FullyReplicated", "ShardedByS3Key"];


/// The values `ProcessingS3DataType` accepts on the wire.
pub const PROCESSING_S3_DATA_TYPE_VALUES: &[&str] = &["ManifestFile", "S3Prefix"];


/// The values `ProcessingS3InputMode` accepts on the wire.
pub const PROCESSING_S3_INPUT_MODE_VALUES: &[&str] = &["File", "Pipe"];


/// The values `ProcessingS3UploadMode` accepts on the wire.
pub const PROCESSING_S3_UPLOAD_MODE_VALUES: &[&str] = &["Continuous", "EndOfJob"];


/// The values `Processor` accepts on the wire.
pub const PROCESSOR_VALUES: &[&str] = &["CPU", "GPU"];


/// The values `ProductionVariantAcceleratorType` accepts on the wire.
pub const PRODUCTION_VARIANT_ACCELERATOR_TYPE_VALUES: &[&str] = &["ml.eia1.large", "ml.eia1.medium", "ml.eia1.xlarge", "ml.eia2.large", "ml.eia2.medium", "ml.eia2.xlarge"];


/// The values `ProductionVariantInferenceAmiVersion` accepts on the wire.
pub const PRODUCTION_VARIANT_INFERENCE_AMI_VERSION_VALUES: &[&str] = &["al2-ami-sagemaker-inference-gpu-2", "al2-ami-sagemaker-inference-gpu-2-1", "al2-ami-sagemaker-inference-gpu-3-1", "al2-ami-sagemaker-inference-neuron-2", "al2023-ami-sagemaker-inference-gpu-4-1"];


/// The values `ProductionVariantInstanceType` accepts on the wire.
pub const PRODUCTION_VARIANT_INSTANCE_TYPE_VALUES: &[&str] = &["ml.c4.2xlarge", "ml.c4.4xlarge", "ml.c4.8xlarge", "ml.c4.large", "ml.c4.xlarge", "ml.c5.18xlarge", "ml.c5.2xlarge", "ml.c5.4xlarge", "ml.c5.9xlarge", "ml.c5.large", "ml.c5.xlarge", "ml.c5d.18xlarge", "ml.c5d.2xlarge", "ml.c5d.4xlarge", "ml.c5d.9xlarge", "ml.c5d.large", "ml.c5d.xlarge", "ml.c6g.12xlarge", "ml.c6g.16xlarge", "ml.c6g.2xlarge", "ml.c6g.4xlarge", "ml.c6g.8xlarge", "ml.c6g.large", "ml.c6g.xlarge", "ml.c6gd.12xlarge", "ml.c6gd.16xlarge", "ml.c6gd.2xlarge", "ml.c6gd.4xlarge", "ml.c6gd.8xlarge", "ml.c6gd.large", "ml.c6gd.xlarge", "ml.c6gn.12xlarge", "ml.c6gn.16xlarge", "ml.c6gn.2xlarge", "ml.c6gn.4xlarge", "ml.c6gn.8xlarge", "ml.c6gn.large", "ml.c6gn.xlarge", "ml.c6i.12xlarge", "ml.c6i.16xlarge", "ml.c6i.24xlarge", "ml.c6i.2xlarge", "ml.c6i.32xlarge", "ml.c6i.4xlarge", "ml.c6i.8xlarge", "ml.c6i.large", "ml.c6i.xlarge", "ml.c6in.12xlarge", "ml.c6in.16xlarge", "ml.c6in.24xlarge", "ml.c6in.2xlarge", "ml.c6in.32xlarge", "ml.c6in.4xlarge", "ml.c6in.8xlarge", "ml.c6in.large", "ml.c6in.xlarge", "ml.c7g.12xlarge", "ml.c7g.16xlarge", "ml.c7g.2xlarge", "ml.c7g.4xlarge", "ml.c7g.8xlarge", "ml.c7g.large", "ml.c7g.xlarge", "ml.c7i.12xlarge", "ml.c7i.16xlarge", "ml.c7i.24xlarge", "ml.c7i.2xlarge", "ml.c7i.48xlarge", "ml.c7i.4xlarge", "ml.c7i.8xlarge", "ml.c7i.large", "ml.c7i.xlarge", "ml.c8g.12xlarge", "ml.c8g.16xlarge", "ml.c8g.24xlarge", "ml.c8g.2xlarge", "ml.c8g.48xlarge", "ml.c8g.4xlarge", "ml.c8g.8xlarge", "ml.c8g.large", "ml.c8g.medium", "ml.c8g.xlarge", "ml.dl1.24xlarge", "ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.inf1.24xlarge", "ml.inf1.2xlarge", "ml.inf1.6xlarge", "ml.inf1.xlarge", "ml.inf2.24xlarge", "ml.inf2.48xlarge", "ml.inf2.8xlarge", "ml.inf2.xlarge", "ml.m4.10xlarge", "ml.m4.16xlarge", "ml.m4.2xlarge", "ml.m4.4xlarge", "ml.m4.xlarge", "ml.m5.12xlarge", "ml.m5.24xlarge", "ml.m5.2xlarge", "ml.m5.4xlarge", "ml.m5.large", "ml.m5.xlarge", "ml.m5d.12xlarge", "ml.m5d.24xlarge", "ml.m5d.2xlarge", "ml.m5d.4xlarge", "ml.m5d.large", "ml.m5d.xlarge", "ml.m6g.12xlarge", "ml.m6g.16xlarge", "ml.m6g.2xlarge", "ml.m6g.4xlarge", "ml.m6g.8xlarge", "ml.m6g.large", "ml.m6g.xlarge", "ml.m6gd.12xlarge", "ml.m6gd.16xlarge", "ml.m6gd.2xlarge", "ml.m6gd.4xlarge", "ml.m6gd.8xlarge", "ml.m6gd.large", "ml.m6gd.xlarge", "ml.m6i.12xlarge", "ml.m6i.16xlarge", "ml.m6i.24xlarge", "ml.m6i.2xlarge", "ml.m6i.32xlarge", "ml.m6i.4xlarge", "ml.m6i.8xlarge", "ml.m6i.large", "ml.m6i.xlarge", "ml.m7i.12xlarge", "ml.m7i.16xlarge", "ml.m7i.24xlarge", "ml.m7i.2xlarge", "ml.m7i.48xlarge", "ml.m7i.4xlarge", "ml.m7i.8xlarge", "ml.m7i.large", "ml.m7i.xlarge", "ml.m8g.12xlarge", "ml.m8g.16xlarge", "ml.m8g.24xlarge", "ml.m8g.2xlarge", "ml.m8g.48xlarge", "ml.m8g.4xlarge", "ml.m8g.8xlarge", "ml.m8g.large", "ml.m8g.medium", "ml.m8g.xlarge", "ml.p2.16xlarge", "ml.p2.8xlarge", "ml.p2.xlarge", "ml.p3.16xlarge", "ml.p3.2xlarge", "ml.p3.8xlarge", "ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5.4xlarge", "ml.p5e.48xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge", "ml.p6-b300.48xlarge", "ml.p6e-gb200.36xlarge", "ml.r5.12xlarge", "ml.r5.24xlarge", "ml.r5.2xlarge", "ml.r5.4xlarge", "ml.r5.large", "ml.r5.xlarge", "ml.r5d.12xlarge", "ml.r5d.24xlarge", "ml.r5d.2xlarge", "ml.r5d.4xlarge", "ml.r5d.large", "ml.r5d.xlarge", "ml.r6g.12xlarge", "ml.r6g.16xlarge", "ml.r6g.2xlarge", "ml.r6g.4xlarge", "ml.r6g.8xlarge", "ml.r6g.large", "ml.r6g.xlarge", "ml.r6gd.12xlarge", "ml.r6gd.16xlarge", "ml.r6gd.2xlarge", "ml.r6gd.4xlarge", "ml.r6gd.8xlarge", "ml.r6gd.large", "ml.r6gd.xlarge", "ml.r6i.12xlarge", "ml.r6i.16xlarge", "ml.r6i.24xlarge", "ml.r6i.2xlarge", "ml.r6i.32xlarge", "ml.r6i.4xlarge", "ml.r6i.8xlarge", "ml.r6i.large", "ml.r6i.xlarge", "ml.r7gd.12xlarge", "ml.r7gd.16xlarge", "ml.r7gd.2xlarge", "ml.r7gd.4xlarge", "ml.r7gd.8xlarge", "ml.r7gd.large", "ml.r7gd.medium", "ml.r7gd.xlarge", "ml.r7i.12xlarge", "ml.r7i.16xlarge", "ml.r7i.24xlarge", "ml.r7i.2xlarge", "ml.r7i.48xlarge", "ml.r7i.4xlarge", "ml.r7i.8xlarge", "ml.r7i.large", "ml.r7i.xlarge", "ml.r8g.12xlarge", "ml.r8g.16xlarge", "ml.r8g.24xlarge", "ml.r8g.2xlarge", "ml.r8g.48xlarge", "ml.r8g.4xlarge", "ml.r8g.8xlarge", "ml.r8g.large", "ml.r8g.medium", "ml.r8g.xlarge", "ml.t2.2xlarge", "ml.t2.large", "ml.t2.medium", "ml.t2.xlarge", "ml.t3.2xlarge", "ml.t3.large", "ml.t3.medium", "ml.t3.xlarge", "ml.trn1.2xlarge", "ml.trn1.32xlarge", "ml.trn1n.32xlarge", "ml.trn2.48xlarge"];


/// The values `ProfilingStatus` accepts on the wire.
pub const PROFILING_STATUS_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `ProjectSortBy` accepts on the wire.
pub const PROJECT_SORT_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `ProjectSortOrder` accepts on the wire.
pub const PROJECT_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `ProjectStatus` accepts on the wire.
pub const PROJECT_STATUS_VALUES: &[&str] = &["CreateCompleted", "CreateFailed", "CreateInProgress", "DeleteCompleted", "DeleteFailed", "DeleteInProgress", "Pending", "UpdateCompleted", "UpdateFailed", "UpdateInProgress"];


/// The values `ProjectType` accepts on the wire.
pub const PROJECT_TYPE_VALUES: &[&str] = &["CLASSIC", "STANDARD"];


/// The values `RStudioServerProAccessStatus` accepts on the wire.
pub const R_STUDIO_SERVER_PRO_ACCESS_STATUS_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `RStudioServerProUserGroup` accepts on the wire.
pub const R_STUDIO_SERVER_PRO_USER_GROUP_VALUES: &[&str] = &["R_STUDIO_ADMIN", "R_STUDIO_USER"];


/// The values `RecommendationJobStatus` accepts on the wire.
pub const RECOMMENDATION_JOB_STATUS_VALUES: &[&str] = &["COMPLETED", "DELETED", "DELETING", "FAILED", "IN_PROGRESS", "PENDING", "STOPPED", "STOPPING"];


/// The values `RecommendationJobSupportedEndpointType` accepts on the wire.
pub const RECOMMENDATION_JOB_SUPPORTED_ENDPOINT_TYPE_VALUES: &[&str] = &["RealTime", "Serverless"];


/// The values `RecommendationJobType` accepts on the wire.
pub const RECOMMENDATION_JOB_TYPE_VALUES: &[&str] = &["Advanced", "Default"];


/// The values `RecommendationStatus` accepts on the wire.
pub const RECOMMENDATION_STATUS_VALUES: &[&str] = &["COMPLETED", "FAILED", "IN_PROGRESS", "NOT_APPLICABLE"];


/// The values `RecommendationStepType` accepts on the wire.
pub const RECOMMENDATION_STEP_TYPE_VALUES: &[&str] = &["BENCHMARK"];


/// The values `RecordWrapper` accepts on the wire.
pub const RECORD_WRAPPER_VALUES: &[&str] = &["None", "RecordIO"];


/// The values `RedshiftResultCompressionType` accepts on the wire.
pub const REDSHIFT_RESULT_COMPRESSION_TYPE_VALUES: &[&str] = &["BZIP2", "GZIP", "None", "SNAPPY", "ZSTD"];


/// The values `RedshiftResultFormat` accepts on the wire.
pub const REDSHIFT_RESULT_FORMAT_VALUES: &[&str] = &["CSV", "PARQUET"];


/// The values `Relation` accepts on the wire.
pub const RELATION_VALUES: &[&str] = &["EqualTo", "GreaterThanOrEqualTo"];


/// The values `RepositoryAccessMode` accepts on the wire.
pub const REPOSITORY_ACCESS_MODE_VALUES: &[&str] = &["Platform", "Vpc"];


/// The values `ReservedCapacityInstanceType` accepts on the wire.
pub const RESERVED_CAPACITY_INSTANCE_TYPE_VALUES: &[&str] = &["ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5.4xlarge", "ml.p5e.48xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge", "ml.p6-b300.48xlarge", "ml.p6e-gb200.36xlarge", "ml.trn1.32xlarge", "ml.trn2.48xlarge"];


/// The values `ReservedCapacityStatus` accepts on the wire.
pub const RESERVED_CAPACITY_STATUS_VALUES: &[&str] = &["Active", "Expired", "Failed", "Pending", "Scheduled"];


/// The values `ReservedCapacityType` accepts on the wire.
pub const RESERVED_CAPACITY_TYPE_VALUES: &[&str] = &["Instance", "UltraServer"];


/// The values `ResourceAssociationStatus` accepts on the wire.
pub const RESOURCE_ASSOCIATION_STATUS_VALUES: &[&str] = &["Active", "Deleting", "Failed", "Pending"];


/// The values `ResourceCatalogSortBy` accepts on the wire.
pub const RESOURCE_CATALOG_SORT_BY_VALUES: &[&str] = &["CreationTime"];


/// The values `ResourceCatalogSortOrder` accepts on the wire.
pub const RESOURCE_CATALOG_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `ResourceSharingStrategy` accepts on the wire.
pub const RESOURCE_SHARING_STRATEGY_VALUES: &[&str] = &["DontLend", "Lend", "LendAndBorrow"];


/// The values `ResourceType` accepts on the wire.
pub const RESOURCE_TYPE_VALUES: &[&str] = &["Endpoint", "Experiment", "ExperimentTrial", "ExperimentTrialComponent", "FeatureGroup", "FeatureMetadata", "HubContent", "HyperParameterTuningJob", "Image", "ImageVersion", "Job", "Model", "ModelCard", "ModelPackage", "ModelPackageGroup", "Pipeline", "PipelineExecution", "PipelineVersion", "Project", "TrainingJob"];


/// The values `RetentionType` accepts on the wire.
pub const RETENTION_TYPE_VALUES: &[&str] = &["Delete", "Retain"];


/// The values `RootAccess` accepts on the wire.
pub const ROOT_ACCESS_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `RoutingStatus` accepts on the wire.
pub const ROUTING_STATUS_VALUES: &[&str] = &["Routable", "Unknown", "Unroutable"];


/// The values `RoutingStrategy` accepts on the wire.
pub const ROUTING_STRATEGY_VALUES: &[&str] = &["KV_AWARE", "LEAST_OUTSTANDING_REQUESTS", "PREFIX_AWARE", "RANDOM"];


/// The values `RuleEvaluationStatus` accepts on the wire.
pub const RULE_EVALUATION_STATUS_VALUES: &[&str] = &["Error", "InProgress", "IssuesFound", "NoIssuesFound", "Stopped", "Stopping"];


/// The values `S3DataDistribution` accepts on the wire.
pub const S3_DATA_DISTRIBUTION_VALUES: &[&str] = &["FullyReplicated", "ShardedByS3Key"];


/// The values `S3DataType` accepts on the wire.
pub const S3_DATA_TYPE_VALUES: &[&str] = &["AugmentedManifestFile", "Converse", "ManifestFile", "S3Prefix"];


/// The values `S3ModelDataType` accepts on the wire.
pub const S3_MODEL_DATA_TYPE_VALUES: &[&str] = &["S3Object", "S3Prefix"];


/// The values `SageMakerImageName` accepts on the wire.
pub const SAGE_MAKER_IMAGE_NAME_VALUES: &[&str] = &["sagemaker_distribution"];


/// The values `SageMakerResourceName` accepts on the wire.
pub const SAGE_MAKER_RESOURCE_NAME_VALUES: &[&str] = &["endpoint", "hyperpod-cluster", "studio-apps", "training-job"];


/// The values `SagemakerServicecatalogStatus` accepts on the wire.
pub const SAGEMAKER_SERVICECATALOG_STATUS_VALUES: &[&str] = &["Disabled", "Enabled"];


/// The values `ScheduleStatus` accepts on the wire.
pub const SCHEDULE_STATUS_VALUES: &[&str] = &["Failed", "Pending", "Scheduled", "Stopped"];


/// The values `SchedulerConfigComponent` accepts on the wire.
pub const SCHEDULER_CONFIG_COMPONENT_VALUES: &[&str] = &["FairShare", "IdleResourceSharing", "PriorityClasses"];


/// The values `SchedulerResourceStatus` accepts on the wire.
pub const SCHEDULER_RESOURCE_STATUS_VALUES: &[&str] = &["CreateFailed", "CreateRollbackFailed", "Created", "Creating", "DeleteFailed", "DeleteRollbackFailed", "Deleted", "Deleting", "UpdateFailed", "UpdateRollbackFailed", "Updated", "Updating"];


/// The values `SearchSortOrder` accepts on the wire.
pub const SEARCH_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `SecondaryStatus` accepts on the wire.
pub const SECONDARY_STATUS_VALUES: &[&str] = &["Completed", "Downloading", "DownloadingTrainingImage", "Failed", "Interrupted", "LaunchingMLInstances", "MaxRuntimeExceeded", "MaxWaitTimeExceeded", "Pending", "PreparingTrainingStack", "Restarting", "Starting", "Stopped", "Stopping", "Training", "Updating", "Uploading"];


/// The values `ServerlessJobType` accepts on the wire.
pub const SERVERLESS_JOB_TYPE_VALUES: &[&str] = &["Evaluation", "FineTuning"];


/// The values `SharingType` accepts on the wire.
pub const SHARING_TYPE_VALUES: &[&str] = &["Private", "Shared"];


/// The values `SkipModelValidation` accepts on the wire.
pub const SKIP_MODEL_VALIDATION_VALUES: &[&str] = &["All", "None"];


/// The values `SlurmHealthComponent` accepts on the wire.
pub const SLURM_HEALTH_COMPONENT_VALUES: &[&str] = &["Slurmdbd"];


/// The values `SlurmHealthReason` accepts on the wire.
pub const SLURM_HEALTH_REASON_VALUES: &[&str] = &["DaemonDisabled", "DaemonDown", "DbUnreachable"];


/// The values `SlurmHealthStatus` accepts on the wire.
pub const SLURM_HEALTH_STATUS_VALUES: &[&str] = &["Healthy", "Unhealthy"];


/// The values `SoftwareUpdateStatus` accepts on the wire.
pub const SOFTWARE_UPDATE_STATUS_VALUES: &[&str] = &["Failed", "InProgress", "PartiallySucceeded", "Pending", "RollbackComplete", "RollbackInProgress", "Succeeded"];


/// The values `SortActionsBy` accepts on the wire.
pub const SORT_ACTIONS_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `SortArtifactsBy` accepts on the wire.
pub const SORT_ARTIFACTS_BY_VALUES: &[&str] = &["CreationTime"];


/// The values `SortAssociationsBy` accepts on the wire.
pub const SORT_ASSOCIATIONS_BY_VALUES: &[&str] = &["CreationTime", "DestinationArn", "DestinationType", "SourceArn", "SourceType"];


/// The values `SortBy` accepts on the wire.
pub const SORT_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `SortClusterSchedulerConfigBy` accepts on the wire.
pub const SORT_CLUSTER_SCHEDULER_CONFIG_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `SortContextsBy` accepts on the wire.
pub const SORT_CONTEXTS_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `SortExperimentsBy` accepts on the wire.
pub const SORT_EXPERIMENTS_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `SortInferenceExperimentsBy` accepts on the wire.
pub const SORT_INFERENCE_EXPERIMENTS_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `SortLineageGroupsBy` accepts on the wire.
pub const SORT_LINEAGE_GROUPS_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `SortMlflowAppBy` accepts on the wire.
pub const SORT_MLFLOW_APP_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `SortOrder` accepts on the wire.
pub const SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `SortPipelineExecutionsBy` accepts on the wire.
pub const SORT_PIPELINE_EXECUTIONS_BY_VALUES: &[&str] = &["CreationTime", "PipelineExecutionArn"];


/// The values `SortPipelinesBy` accepts on the wire.
pub const SORT_PIPELINES_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `SortQuotaBy` accepts on the wire.
pub const SORT_QUOTA_BY_VALUES: &[&str] = &["ClusterArn", "CreationTime", "Name", "Status"];


/// The values `SortTrackingServerBy` accepts on the wire.
pub const SORT_TRACKING_SERVER_BY_VALUES: &[&str] = &["CreationTime", "Name", "Status"];


/// The values `SortTrialComponentsBy` accepts on the wire.
pub const SORT_TRIAL_COMPONENTS_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `SortTrialsBy` accepts on the wire.
pub const SORT_TRIALS_BY_VALUES: &[&str] = &["CreationTime", "Name"];


/// The values `SpaceFeature` accepts on the wire.
pub const SPACE_FEATURE_VALUES: &[&str] = &["QuickStartTemplates", "RemoteAccess", "SharedSpaceCreation"];


/// The values `SpaceSortKey` accepts on the wire.
pub const SPACE_SORT_KEY_VALUES: &[&str] = &["CreationTime", "LastModifiedTime"];


/// The values `SpaceStatus` accepts on the wire.
pub const SPACE_STATUS_VALUES: &[&str] = &["Delete_Failed", "Deleting", "Failed", "InService", "Pending", "Update_Failed", "Updating"];


/// The values `SplitType` accepts on the wire.
pub const SPLIT_TYPE_VALUES: &[&str] = &["Line", "None", "RecordIO", "TFRecord"];


/// The values `StageStatus` accepts on the wire.
pub const STAGE_STATUS_VALUES: &[&str] = &["CREATING", "DEPLOYED", "FAILED", "INPROGRESS", "READYTODEPLOY", "STARTING", "STOPPED", "STOPPING"];


/// The values `Statistic` accepts on the wire.
pub const STATISTIC_VALUES: &[&str] = &["Average", "Maximum", "Minimum", "SampleCount", "Sum"];


/// The values `StepStatus` accepts on the wire.
pub const STEP_STATUS_VALUES: &[&str] = &["Executing", "Failed", "Starting", "Stopped", "Stopping", "Succeeded"];


/// The values `StorageType` accepts on the wire.
pub const STORAGE_TYPE_VALUES: &[&str] = &["InMemory", "Standard", "Standard_V2"];


/// The values `StudioLifecycleConfigAppType` accepts on the wire.
pub const STUDIO_LIFECYCLE_CONFIG_APP_TYPE_VALUES: &[&str] = &["CodeEditor", "JupyterLab", "JupyterServer", "KernelGateway"];


/// The values `StudioLifecycleConfigSortKey` accepts on the wire.
pub const STUDIO_LIFECYCLE_CONFIG_SORT_KEY_VALUES: &[&str] = &["CreationTime", "LastModifiedTime", "Name"];


/// The values `StudioWebPortal` accepts on the wire.
pub const STUDIO_WEB_PORTAL_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `TableFormat` accepts on the wire.
pub const TABLE_FORMAT_VALUES: &[&str] = &["Default", "Glue", "Iceberg"];


/// The values `TagPropagation` accepts on the wire.
pub const TAG_PROPAGATION_VALUES: &[&str] = &["DISABLED", "ENABLED"];


/// The values `TargetDevice` accepts on the wire.
pub const TARGET_DEVICE_VALUES: &[&str] = &["aisage", "amba_cv2", "amba_cv22", "amba_cv25", "coreml", "deeplens", "imx8mplus", "imx8qm", "jacinto_tda4vm", "jetson_nano", "jetson_tx1", "jetson_tx2", "jetson_xavier", "lambda", "ml_c4", "ml_c5", "ml_c6g", "ml_eia2", "ml_g4dn", "ml_inf1", "ml_inf2", "ml_m4", "ml_m5", "ml_m6g", "ml_p2", "ml_p3", "ml_trn1", "qcs603", "qcs605", "rasp3b", "rasp4b", "rk3288", "rk3399", "sbe_c", "sitara_am57x", "x86_win32", "x86_win64"];


/// The values `TargetPlatformAccelerator` accepts on the wire.
pub const TARGET_PLATFORM_ACCELERATOR_VALUES: &[&str] = &["INTEL_GRAPHICS", "MALI", "NNA", "NVIDIA"];


/// The values `TargetPlatformArch` accepts on the wire.
pub const TARGET_PLATFORM_ARCH_VALUES: &[&str] = &["ARM64", "ARM_EABI", "ARM_EABIHF", "X86", "X86_64"];


/// The values `TargetPlatformOs` accepts on the wire.
pub const TARGET_PLATFORM_OS_VALUES: &[&str] = &["ANDROID", "LINUX"];


/// The values `ThroughputMode` accepts on the wire.
pub const THROUGHPUT_MODE_VALUES: &[&str] = &["OnDemand", "Provisioned"];


/// The values `TrackingServerMaintenanceStatus` accepts on the wire.
pub const TRACKING_SERVER_MAINTENANCE_STATUS_VALUES: &[&str] = &["MaintenanceComplete", "MaintenanceFailed", "MaintenanceInProgress"];


/// The values `TrackingServerSize` accepts on the wire.
pub const TRACKING_SERVER_SIZE_VALUES: &[&str] = &["Large", "Medium", "Small"];


/// The values `TrackingServerStatus` accepts on the wire.
pub const TRACKING_SERVER_STATUS_VALUES: &[&str] = &["CreateFailed", "Created", "Creating", "DeleteFailed", "Deleting", "MaintenanceComplete", "MaintenanceFailed", "MaintenanceInProgress", "StartFailed", "Started", "Starting", "StopFailed", "Stopped", "Stopping", "UpdateFailed", "Updated", "Updating"];


/// The values `TrafficRoutingConfigType` accepts on the wire.
pub const TRAFFIC_ROUTING_CONFIG_TYPE_VALUES: &[&str] = &["ALL_AT_ONCE", "CANARY", "LINEAR"];


/// The values `TrafficType` accepts on the wire.
pub const TRAFFIC_TYPE_VALUES: &[&str] = &["PHASES", "STAIRS"];


/// The values `TrainingInputMode` accepts on the wire.
pub const TRAINING_INPUT_MODE_VALUES: &[&str] = &["FastFile", "File", "Pipe"];


/// The values `TrainingInstanceType` accepts on the wire.
pub const TRAINING_INSTANCE_TYPE_VALUES: &[&str] = &["ml.c4.2xlarge", "ml.c4.4xlarge", "ml.c4.8xlarge", "ml.c4.xlarge", "ml.c5.18xlarge", "ml.c5.2xlarge", "ml.c5.4xlarge", "ml.c5.9xlarge", "ml.c5.xlarge", "ml.c5n.18xlarge", "ml.c5n.2xlarge", "ml.c5n.4xlarge", "ml.c5n.9xlarge", "ml.c5n.xlarge", "ml.c6i.12xlarge", "ml.c6i.16xlarge", "ml.c6i.24xlarge", "ml.c6i.2xlarge", "ml.c6i.32xlarge", "ml.c6i.4xlarge", "ml.c6i.8xlarge", "ml.c6i.xlarge", "ml.c7i-flex.12xlarge", "ml.c7i-flex.16xlarge", "ml.c7i-flex.2xlarge", "ml.c7i-flex.4xlarge", "ml.c7i-flex.8xlarge", "ml.c7i-flex.xlarge", "ml.c7i.12xlarge", "ml.c7i.16xlarge", "ml.c7i.24xlarge", "ml.c7i.2xlarge", "ml.c7i.48xlarge", "ml.c7i.4xlarge", "ml.c7i.8xlarge", "ml.c7i.large", "ml.c7i.xlarge", "ml.c8i-flex.12xlarge", "ml.c8i-flex.16xlarge", "ml.c8i-flex.2xlarge", "ml.c8i-flex.4xlarge", "ml.c8i-flex.8xlarge", "ml.c8i-flex.xlarge", "ml.c8i.12xlarge", "ml.c8i.16xlarge", "ml.c8i.24xlarge", "ml.c8i.2xlarge", "ml.c8i.32xlarge", "ml.c8i.48xlarge", "ml.c8i.4xlarge", "ml.c8i.8xlarge", "ml.c8i.96xlarge", "ml.c8i.xlarge", "ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.g7e.12xlarge", "ml.g7e.24xlarge", "ml.g7e.2xlarge", "ml.g7e.48xlarge", "ml.g7e.4xlarge", "ml.g7e.8xlarge", "ml.m4.10xlarge", "ml.m4.16xlarge", "ml.m4.2xlarge", "ml.m4.4xlarge", "ml.m4.xlarge", "ml.m5.12xlarge", "ml.m5.24xlarge", "ml.m5.2xlarge", "ml.m5.4xlarge", "ml.m5.large", "ml.m5.xlarge", "ml.m6i.12xlarge", "ml.m6i.16xlarge", "ml.m6i.24xlarge", "ml.m6i.2xlarge", "ml.m6i.32xlarge", "ml.m6i.4xlarge", "ml.m6i.8xlarge", "ml.m6i.large", "ml.m6i.xlarge", "ml.m7i-flex.12xlarge", "ml.m7i-flex.16xlarge", "ml.m7i-flex.2xlarge", "ml.m7i-flex.4xlarge", "ml.m7i-flex.8xlarge", "ml.m7i-flex.large", "ml.m7i-flex.xlarge", "ml.m7i.12xlarge", "ml.m7i.16xlarge", "ml.m7i.24xlarge", "ml.m7i.2xlarge", "ml.m7i.48xlarge", "ml.m7i.4xlarge", "ml.m7i.8xlarge", "ml.m7i.large", "ml.m7i.xlarge", "ml.m8i-flex.12xlarge", "ml.m8i-flex.16xlarge", "ml.m8i-flex.2xlarge", "ml.m8i-flex.4xlarge", "ml.m8i-flex.8xlarge", "ml.m8i-flex.large", "ml.m8i-flex.xlarge", "ml.m8i.12xlarge", "ml.m8i.16xlarge", "ml.m8i.24xlarge", "ml.m8i.2xlarge", "ml.m8i.32xlarge", "ml.m8i.48xlarge", "ml.m8i.4xlarge", "ml.m8i.8xlarge", "ml.m8i.96xlarge", "ml.m8i.large", "ml.m8i.xlarge", "ml.p2.16xlarge", "ml.p2.8xlarge", "ml.p2.xlarge", "ml.p3.16xlarge", "ml.p3.2xlarge", "ml.p3.8xlarge", "ml.p3dn.24xlarge", "ml.p4d.24xlarge", "ml.p4de.24xlarge", "ml.p5.48xlarge", "ml.p5.4xlarge", "ml.p5e.48xlarge", "ml.p5en.48xlarge", "ml.p6-b200.48xlarge", "ml.p6-b300.48xlarge", "ml.p6e-gb200.36xlarge", "ml.r5.12xlarge", "ml.r5.16xlarge", "ml.r5.24xlarge", "ml.r5.2xlarge", "ml.r5.4xlarge", "ml.r5.8xlarge", "ml.r5.large", "ml.r5.xlarge", "ml.r5d.12xlarge", "ml.r5d.16xlarge", "ml.r5d.24xlarge", "ml.r5d.2xlarge", "ml.r5d.4xlarge", "ml.r5d.8xlarge", "ml.r5d.large", "ml.r5d.xlarge", "ml.r6i.12xlarge", "ml.r6i.16xlarge", "ml.r6i.24xlarge", "ml.r6i.2xlarge", "ml.r6i.32xlarge", "ml.r6i.4xlarge", "ml.r6i.8xlarge", "ml.r6i.large", "ml.r6i.xlarge", "ml.r7i.12xlarge", "ml.r7i.16xlarge", "ml.r7i.24xlarge", "ml.r7i.2xlarge", "ml.r7i.48xlarge", "ml.r7i.4xlarge", "ml.r7i.8xlarge", "ml.r7i.large", "ml.r7i.xlarge", "ml.r8i-flex.12xlarge", "ml.r8i-flex.16xlarge", "ml.r8i-flex.2xlarge", "ml.r8i-flex.4xlarge", "ml.r8i-flex.8xlarge", "ml.r8i-flex.large", "ml.r8i-flex.xlarge", "ml.r8i.12xlarge", "ml.r8i.16xlarge", "ml.r8i.24xlarge", "ml.r8i.2xlarge", "ml.r8i.32xlarge", "ml.r8i.48xlarge", "ml.r8i.4xlarge", "ml.r8i.8xlarge", "ml.r8i.96xlarge", "ml.r8i.large", "ml.r8i.xlarge", "ml.t3.2xlarge", "ml.t3.large", "ml.t3.medium", "ml.t3.xlarge", "ml.trn1.2xlarge", "ml.trn1.32xlarge", "ml.trn1n.32xlarge", "ml.trn2.48xlarge"];


/// The values `TrainingJobEarlyStoppingType` accepts on the wire.
pub const TRAINING_JOB_EARLY_STOPPING_TYPE_VALUES: &[&str] = &["Auto", "Off"];


/// The values `TrainingJobSortByOptions` accepts on the wire.
pub const TRAINING_JOB_SORT_BY_OPTIONS_VALUES: &[&str] = &["CreationTime", "FinalObjectiveMetricValue", "Name", "Status"];


/// The values `TrainingJobStatus` accepts on the wire.
pub const TRAINING_JOB_STATUS_VALUES: &[&str] = &["Completed", "Deleting", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `TrainingPlanFilterName` accepts on the wire.
pub const TRAINING_PLAN_FILTER_NAME_VALUES: &[&str] = &["Status"];


/// The values `TrainingPlanSortBy` accepts on the wire.
pub const TRAINING_PLAN_SORT_BY_VALUES: &[&str] = &["StartTime", "Status", "TrainingPlanName"];


/// The values `TrainingPlanSortOrder` accepts on the wire.
pub const TRAINING_PLAN_SORT_ORDER_VALUES: &[&str] = &["Ascending", "Descending"];


/// The values `TrainingPlanStatus` accepts on the wire.
pub const TRAINING_PLAN_STATUS_VALUES: &[&str] = &["Active", "Expired", "Failed", "Pending", "Scheduled"];


/// The values `TrainingRepositoryAccessMode` accepts on the wire.
pub const TRAINING_REPOSITORY_ACCESS_MODE_VALUES: &[&str] = &["Platform", "Vpc"];


/// The values `TrainingSessionStatus` accepts on the wire.
pub const TRAINING_SESSION_STATUS_VALUES: &[&str] = &["Blocked", "Created", "Deleting", "DeletionFailed", "Expired", "Failed", "Running", "Scheduled", "Stopped", "Stopping"];


/// The values `TransformInstanceType` accepts on the wire.
pub const TRANSFORM_INSTANCE_TYPE_VALUES: &[&str] = &["ml.c4.2xlarge", "ml.c4.4xlarge", "ml.c4.8xlarge", "ml.c4.xlarge", "ml.c5.18xlarge", "ml.c5.2xlarge", "ml.c5.4xlarge", "ml.c5.9xlarge", "ml.c5.xlarge", "ml.c6i.12xlarge", "ml.c6i.16xlarge", "ml.c6i.24xlarge", "ml.c6i.2xlarge", "ml.c6i.32xlarge", "ml.c6i.4xlarge", "ml.c6i.8xlarge", "ml.c6i.large", "ml.c6i.xlarge", "ml.c7i.12xlarge", "ml.c7i.16xlarge", "ml.c7i.24xlarge", "ml.c7i.2xlarge", "ml.c7i.48xlarge", "ml.c7i.4xlarge", "ml.c7i.8xlarge", "ml.c7i.large", "ml.c7i.xlarge", "ml.g4dn.12xlarge", "ml.g4dn.16xlarge", "ml.g4dn.2xlarge", "ml.g4dn.4xlarge", "ml.g4dn.8xlarge", "ml.g4dn.xlarge", "ml.g5.12xlarge", "ml.g5.16xlarge", "ml.g5.24xlarge", "ml.g5.2xlarge", "ml.g5.48xlarge", "ml.g5.4xlarge", "ml.g5.8xlarge", "ml.g5.xlarge", "ml.g6.12xlarge", "ml.g6.16xlarge", "ml.g6.24xlarge", "ml.g6.2xlarge", "ml.g6.48xlarge", "ml.g6.4xlarge", "ml.g6.8xlarge", "ml.g6.xlarge", "ml.g6e.12xlarge", "ml.g6e.16xlarge", "ml.g6e.24xlarge", "ml.g6e.2xlarge", "ml.g6e.48xlarge", "ml.g6e.4xlarge", "ml.g6e.8xlarge", "ml.g6e.xlarge", "ml.g7.12xlarge", "ml.g7.24xlarge", "ml.g7.2xlarge", "ml.g7.48xlarge", "ml.g7.4xlarge", "ml.g7.8xlarge", "ml.inf2.24xlarge", "ml.inf2.48xlarge", "ml.inf2.8xlarge", "ml.inf2.xlarge", "ml.m4.10xlarge", "ml.m4.16xlarge", "ml.m4.2xlarge", "ml.m4.4xlarge", "ml.m4.xlarge", "ml.m5.12xlarge", "ml.m5.24xlarge", "ml.m5.2xlarge", "ml.m5.4xlarge", "ml.m5.large", "ml.m5.xlarge", "ml.m6i.12xlarge", "ml.m6i.16xlarge", "ml.m6i.24xlarge", "ml.m6i.2xlarge", "ml.m6i.32xlarge", "ml.m6i.4xlarge", "ml.m6i.8xlarge", "ml.m6i.large", "ml.m6i.xlarge", "ml.m7i.12xlarge", "ml.m7i.16xlarge", "ml.m7i.24xlarge", "ml.m7i.2xlarge", "ml.m7i.48xlarge", "ml.m7i.4xlarge", "ml.m7i.8xlarge", "ml.m7i.large", "ml.m7i.xlarge", "ml.p2.16xlarge", "ml.p2.8xlarge", "ml.p2.xlarge", "ml.p3.16xlarge", "ml.p3.2xlarge", "ml.p3.8xlarge", "ml.r6i.12xlarge", "ml.r6i.16xlarge", "ml.r6i.24xlarge", "ml.r6i.2xlarge", "ml.r6i.32xlarge", "ml.r6i.4xlarge", "ml.r6i.8xlarge", "ml.r6i.large", "ml.r6i.xlarge", "ml.r7i.12xlarge", "ml.r7i.16xlarge", "ml.r7i.24xlarge", "ml.r7i.2xlarge", "ml.r7i.48xlarge", "ml.r7i.4xlarge", "ml.r7i.8xlarge", "ml.r7i.large", "ml.r7i.xlarge", "ml.trn1.2xlarge", "ml.trn1.32xlarge"];


/// The values `TransformJobStatus` accepts on the wire.
pub const TRANSFORM_JOB_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `TrialComponentPrimaryStatus` accepts on the wire.
pub const TRIAL_COMPONENT_PRIMARY_STATUS_VALUES: &[&str] = &["Completed", "Failed", "InProgress", "Stopped", "Stopping"];


/// The values `TtlDurationUnit` accepts on the wire.
pub const TTL_DURATION_UNIT_VALUES: &[&str] = &["Days", "Hours", "Minutes", "Seconds", "Weeks"];


/// The values `UltraServerHealthStatus` accepts on the wire.
pub const ULTRA_SERVER_HEALTH_STATUS_VALUES: &[&str] = &["Impaired", "Insufficient-Data", "OK"];


/// The values `UserProfileSortKey` accepts on the wire.
pub const USER_PROFILE_SORT_KEY_VALUES: &[&str] = &["CreationTime", "LastModifiedTime"];


/// The values `UserProfileStatus` accepts on the wire.
pub const USER_PROFILE_STATUS_VALUES: &[&str] = &["Delete_Failed", "Deleting", "Failed", "InService", "Pending", "Update_Failed", "Updating"];


/// The values `VariantPropertyType` accepts on the wire.
pub const VARIANT_PROPERTY_TYPE_VALUES: &[&str] = &["DataCaptureConfig", "DesiredInstanceCount", "DesiredWeight"];


/// The values `VariantStatus` accepts on the wire.
pub const VARIANT_STATUS_VALUES: &[&str] = &["ActivatingTraffic", "Baking", "Creating", "Deleting", "Updating"];


/// The values `VendorGuidance` accepts on the wire.
pub const VENDOR_GUIDANCE_VALUES: &[&str] = &["ARCHIVED", "NOT_PROVIDED", "STABLE", "TO_BE_ARCHIVED"];


/// The values `VolumeAttachmentStatus` accepts on the wire.
pub const VOLUME_ATTACHMENT_STATUS_VALUES: &[&str] = &["attached", "attaching", "busy", "detached", "detaching"];


/// The values `WarmPoolResourceStatus` accepts on the wire.
pub const WARM_POOL_RESOURCE_STATUS_VALUES: &[&str] = &["Available", "InUse", "Reused", "Terminated"];


/// The values `WorkforceIpAddressType` accepts on the wire.
pub const WORKFORCE_IP_ADDRESS_TYPE_VALUES: &[&str] = &["dualstack", "ipv4"];


/// The values `WorkforceStatus` accepts on the wire.
pub const WORKFORCE_STATUS_VALUES: &[&str] = &["Active", "Deleting", "Failed", "Initializing", "Updating"];
