Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 2bfa27270c2da71b30bb6e13dfecd67b72571102

# promotionTier is never reported for an Aurora cluster member, on the false premise that the RDS inventory records none

_Filed: 2026-12-23T17:29:54Z_
_Operation: GetRDSDatabaseRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2bfa27270c2da71b30bb6e13dfecd67b72571102`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RDSDBRecommendation$promotionTier` can never be populated. The crate declares the member's rule for itself — `RdsDatabaseDetail::promotion_tier` is documented as "`RDSDBRecommendation$promotionTier`, set only for an Aurora cluster member" — and `rds_recommendation` faithfully copies it onto the wire (`promotion_tier: detail.promotion_tier`). But the ONE place in the crate that ever builds an `RdsDatabaseDetail` hardcodes `promotion_tier: None`, justified by a comment that states "The Amazon RDS inventory records no promotion tier for an instance".

That premise is false against this repository. The analysis function is handed `record: &rds::state::DbInstanceRecord` (`use ::service_com_amazonaws_rds_amazonrdsv19 as rds`), and that struct carries `pub promotion_tier: i32` plus a `promotion_tier()` accessor that returns `Some` for exactly the instances the compute-optimizer doc names — the members of a DB cluster. The very next line of the same struct literal already reads the field that decides cluster membership (`db_cluster_identifier: record.db_cluster_identifier.clone()`), so the analysis reports a database as a cluster member while claiming the tier that orders that cluster's failover is unavailable.

Two observable consequences, both from the same hardcoded `None`:
* `GetRDSDatabaseRecommendations` (and `GetRDSDatabaseRecommendationProjectedMetrics`'s sibling reader of the same row) omits `promotionTier` for every Aurora cluster member, even though the RDS store holds a value for it.
* `ExportRDSDatabaseRecommendations` declares `PromotionTier` as an `ExportableRDSDBField` and `rds_database_row` has a branch to write that column, but the branch is unreachable: an export that selects `PromotionTier` (or that selects no `fieldsToExport` and therefore gets every declared field) emits a column that is blank on every row of every account.

There is no new behaviour to design: the value is a direct copy of an already-stored integer, under the cluster-member condition the crate's own struct doc already states and the RDS crate's own accessor already implements.

## Evidence

The modelled member — `smithy_query(query="doc", shape="com.amazonaws.computeoptimizer#RDSDBRecommendation", member="promotionTier")`:
```
"documentation": "<p>The promotion tier for the Aurora instance.</p>"
```

This crate's own rule for the field — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:2959-2960:
```
    /// `RDSDBRecommendation$promotionTier`, set only for an Aurora cluster member.
    pub promotion_tier: Option<i32>,
```
and the reader that copies it to the wire — src/state.rs:3616:
```
            promotion_tier: detail.promotion_tier,
```

The ONE producer of `RdsDatabaseDetail` in the whole crate (`grep "RdsDatabaseDetail {"` matches only the definition at state.rs:2954 and this literal), which makes the rule above unreachable — src/state/rds_inventory.rs:320-326:
```
        rds_database: Some(RdsDatabaseDetail {
            engine: Some(record.engine.clone()),
            engine_version: record.engine_version.clone(),
            // The Amazon RDS inventory records no promotion tier for an instance, so the
            // analysis has none to report.
            promotion_tier: None,
            db_cluster_identifier: record.db_cluster_identifier.clone(),
```
The record that comment is about is the one this very function takes — src/state/rds_inventory.rs:31 and :227-233:
```
use ::service_com_amazonaws_rds_amazonrdsv19 as rds;
...
fn analysed_database(
    store: &AnalysisInputs,
    observations: &cloudwatch::state::ComAmazonawsCloudwatchGraniteserviceversion20100801State,
    record: &rds::state::DbInstanceRecord,
```
and that record DOES hold a promotion tier — services/service-com-amazonaws-rds-amazonrdsv19/src/state/instances.rs:345-352:
```
    /// `PromotionTier`: "the order of priority in which an Aurora Replica is promoted to
    /// the primary instance after a failure of the existing primary instance" — what the
    /// request set, else the documented default [`DEFAULT_PROMOTION_TIER`].
    ///
    /// Stored for every instance, because every request that creates or modifies one can
    /// name it, and reported for the instances it orders: the members of a DB cluster
    /// ([`Self::promotion_tier`]).
    pub promotion_tier: i32,
```
with the cluster-member condition already implemented — services/service-com-amazonaws-rds-amazonrdsv19/src/state/instances.rs:1297-1301:
```
    pub fn promotion_tier(&self) -> Option<i32> {
        self.db_cluster_identifier
            .as_ref()
            .map(|_| self.promotion_tier)
    }
```

The dead export column — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/export.rs:2161-2168:
```
    put(
        &mut row,
        "DBClusterIdentifier",
        text(&recommendation.db_cluster_identifier),
    );
    if let Some(tier) = recommendation.promotion_tier {
        put(&mut row, "PromotionTier", tier.to_string());
    }
```
while `PromotionTier` is a declared exportable field — src/ops/types/shared_types.rs:360 (`EXPORTABLE_R_D_S_D_B_FIELD_VALUES`): `..., "MultiAZDBInstance", "PromotionTier", "ResourceArn", ...`, and `export_columns` gives a request naming no `fieldsToExport` "every field the model declares for this resource type" (src/state/export.rs:682-684).

Test coverage of the surrounding behaviour that must keep working: tests/all/rds_database_recommendations.rs, tests/all/rds_database_recommendation_options.rs, tests/all/rds_database_inventory_analysis.rs and tests/all/rds_database_recommendations_export_file.rs (the exported RDS columns).

## Steps to Reproduce

1. Create an Aurora DB cluster and a cluster member DB instance in the RDS emulator (CreateDBInstance with DBClusterIdentifier set, so DbInstanceRecord::promotion_tier() returns Some), and confirm with DescribeDBInstances that the instance reports a PromotionTier.
2. Publish CPU utilization for that instance so the Compute Optimizer analysis has an input, UpdateEnrollmentStatus to Active, and wait for the analysis delay.
3. Call GetRDSDatabaseRecommendations and read the recommendation for that database: dbClusterIdentifier is reported (src/state/rds_inventory.rs:326) but promotionTier is absent, because src/state/rds_inventory.rs:325 hardcodes `promotion_tier: None` and src/state.rs:3616 only forwards that value.
4. Call ExportRDSDatabaseRecommendations with no fieldsToExport (so every ExportableRDSDBField is a column, including PromotionTier), poll DescribeRecommendationExportJobs to Complete, then GetObject the export file: the PromotionTier column is blank on the cluster member's row, because the `if let Some(tier)` branch at src/state/export.rs:2166 can never be taken.
