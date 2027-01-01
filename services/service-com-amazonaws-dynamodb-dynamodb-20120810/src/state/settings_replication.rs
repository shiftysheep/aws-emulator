// SPDX-License-Identifier: CC0-1.0

//! Whether a table's SETTINGS are replicated across its replication group, and which of them:
//! the `GlobalTableSettingsReplicationMode` a create or an update sets and every description
//! of the table reports back.
//!
//! The mode is one of `ENABLED`, `DISABLED` and `ENABLED_WITH_OVERRIDES`
//! (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#GlobalTableSettingsReplicationMode")`), and the third of
//! them is a mode of a REPLICATION GROUP: it says the group replicates its settings while
//! letting a replica override some of them, which a table that has no replica has nothing to
//! override for. So a Regional table — one that is its own only regional table — takes the
//! two plain modes and is refused the overriding one, whichever call asks for it.

use super::*;

/// The three values the member takes, as the model declares them
/// ([`crate::ops::types::GLOBAL_TABLE_SETTINGS_REPLICATION_MODE_VALUES`] is that list, in
/// the order a refusal states it).
pub const SETTINGS_REPLICATION_ENABLED: &str = "ENABLED";
pub const SETTINGS_REPLICATION_DISABLED: &str = "DISABLED";
pub const SETTINGS_REPLICATION_ENABLED_WITH_OVERRIDES: &str = "ENABLED_WITH_OVERRIDES";

/// The member a settings-replication mode is asked through, as every refusal about it names
/// it.
const SETTINGS_REPLICATION_MEMBER: &str = "GlobalTableSettingsReplicationMode";

/// The mode a request leaves a table in, or `None` for a request that names none — which
/// leaves the mode in force exactly as it was.
///
/// `requested` is the value the request named, `in_force` the mode the table carries now, and
/// `replicated` whether the table is part of a replication group as it stands — the replicas it
/// already holds, since a mode is a setting of the group the table is in rather than of the one
/// a request is about to establish: a mode outside the model's own value set is refused as the
/// member it was sent in, and the overriding mode is refused for a table with no replica to
/// override anything ([`regional_table_settings_replication`]).
pub fn resolved_settings_replication_mode(
    requested: Option<&str>,
    in_force: Option<&str>,
    replicated: bool,
) -> Result<Option<String>, RequestError> {
    let Some(requested) = requested else {
        return Ok(in_force.map(str::to_string));
    };
    if !crate::ops::types::GLOBAL_TABLE_SETTINGS_REPLICATION_MODE_VALUES.contains(&requested) {
        return Err(invalid_member(
            SETTINGS_REPLICATION_MEMBER,
            Some(requested),
            &enum_value_requirement(
                crate::ops::types::GLOBAL_TABLE_SETTINGS_REPLICATION_MODE_VALUES,
            ),
        ));
    }
    if requested == SETTINGS_REPLICATION_ENABLED_WITH_OVERRIDES && !replicated {
        return Err(RequestError::Validation(
            regional_table_settings_replication(requested),
        ));
    }
    Ok(Some(requested.to_string()))
}

/// The mode a DESCRIPTION reports for a table carrying `in_force`, or `None` for a table that
/// replicates no settings.
///
/// `DISABLED` is the state of a table whose settings are not replicated, which is the state of
/// every table no call has set a mode on: the member states the settings replication a table
/// HAS, so a table that has none carries no member for it — a client reads the mode back until
/// an update disables it, and from then on reads nothing, exactly as it read nothing before the
/// mode was ever set.
pub fn reported_settings_replication_mode(in_force: Option<&str>) -> Option<String> {
    in_force
        .filter(|mode| *mode != SETTINGS_REPLICATION_DISABLED)
        .map(str::to_string)
}

/// AWS's text for the overriding mode asked for a REGIONAL table: the clause names the value
/// the request sent and the member it sent it in, and then the constraint — that a table
/// which is its own only regional table takes the two plain modes — and nothing of the table
/// or of the group it is not part of.
fn regional_table_settings_replication(requested: &str) -> String {
    format!(
        "Value '{requested}'  at '{SETTINGS_REPLICATION_MEMBER}' failed to satisfy \
         constraint: Only ENABLED and DISABLED settings replication are supported for a \
         Regional Table."
    )
}
