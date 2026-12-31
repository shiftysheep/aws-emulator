// SPDX-License-Identifier: CC0-1.0

//! One security group as this service's wire carries it, and the four answers that report
//! one: the shape with its schema and its codec written out instead of derived.
//!
//! # Why this module exists
//!
//! `#[smithy_macros::smithy(shape = ...)]` derives a structure's `Schema`, its serializer
//! and its deserializer from the model's member list and admits EXACTLY that list, so a
//! shape whose settings member carries members the on-disk model does not declare cannot be
//! derived. Those members live one level down, on
//! [`crate::service::types_local::security_group_settings_wire::SecurityGroupSettings`];
//! this module exists because the `SecurityGroup` around them, and the four answer shapes
//! around that, have to name the hand-written settings rather than the rendered ones.
//!
//! Every member below is the model's own, in the model's own order
//! (`smithy_query(query="shape",shape="SecurityGroup")`): nothing is added at this level.
//! `activeDirectoryGuid` is written ALWAYS, as an explicit null for a group that mirrors no
//! directory group, because a member of a derived shape is written only when it holds a
//! value and the recorded wire carries the member on every group — which is the one thing
//! about this level the derive could not express either.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model update
//! rewrites it and lists only the modules the generator rendered, which drops a
//! hand-authored module's `mod` line and stops the crate building.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeType};

use crate::ops::types::{member_schema, SERVICE_NAMESPACE};
use crate::service::types_local::security_group_settings_wire::SecurityGroupSettings;

/// One security group, as every operation of this API that reports one reports it.
#[derive(Debug, Clone, Default)]
pub struct SecurityGroup {
    pub active_members: i32,
    pub bot_members: i32,
    /// The directory group this one mirrors. Written always, as an explicit null for a
    /// group that mirrors none — which is every group here, nothing synchronizing with a
    /// directory.
    pub active_directory_guid: Option<String>,
    pub id: String,
    pub is_default: bool,
    pub name: String,
    pub modified: i32,
    pub security_group_settings: SecurityGroupSettings,
}

impl SecurityGroup {
    pub const M_ACTIVE_MEMBERS: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$activeMembers",
        SERVICE_NAMESPACE,
        "activeMembers",
        ShapeType::Integer,
        0,
    );
    pub const M_BOT_MEMBERS: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$botMembers",
        SERVICE_NAMESPACE,
        "botMembers",
        ShapeType::Integer,
        1,
    );
    pub const M_ACTIVE_DIRECTORY_GUID: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$activeDirectoryGuid",
        SERVICE_NAMESPACE,
        "activeDirectoryGuid",
        ShapeType::String,
        2,
    );
    pub const M_ID: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$id",
        SERVICE_NAMESPACE,
        "id",
        ShapeType::String,
        3,
    );
    pub const M_IS_DEFAULT: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$isDefault",
        SERVICE_NAMESPACE,
        "isDefault",
        ShapeType::Boolean,
        4,
    );
    pub const M_NAME: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$name",
        SERVICE_NAMESPACE,
        "name",
        ShapeType::String,
        5,
    );
    pub const M_MODIFIED: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$modified",
        SERVICE_NAMESPACE,
        "modified",
        ShapeType::Integer,
        6,
    );
    pub const M_SECURITY_GROUP_SETTINGS: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroup$securityGroupSettings",
        SERVICE_NAMESPACE,
        "securityGroupSettings",
        ShapeType::Structure,
        7,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.wickr#SecurityGroup",
            SERVICE_NAMESPACE,
            "SecurityGroup",
        ),
        ShapeType::Structure,
        &[
            &Self::M_ACTIVE_MEMBERS,
            &Self::M_BOT_MEMBERS,
            &Self::M_ACTIVE_DIRECTORY_GUID,
            &Self::M_ID,
            &Self::M_IS_DEFAULT,
            &Self::M_NAME,
            &Self::M_MODIFIED,
            &Self::M_SECURITY_GROUP_SETTINGS,
        ],
    );
}

pub static SECURITY_GROUP_SCHEMA: &Schema = &SecurityGroup::SCHEMA;

impl SerializableStruct for SecurityGroup {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_integer(&Self::M_ACTIVE_MEMBERS, self.active_members)?;
        s.write_integer(&Self::M_BOT_MEMBERS, self.bot_members)?;
        match self.active_directory_guid.as_ref() {
            Some(guid) => s.write_string(&Self::M_ACTIVE_DIRECTORY_GUID, guid.as_str())?,
            None => s.write_null(&Self::M_ACTIVE_DIRECTORY_GUID)?,
        }
        s.write_string(&Self::M_ID, self.id.as_str())?;
        s.write_boolean(&Self::M_IS_DEFAULT, self.is_default)?;
        s.write_string(&Self::M_NAME, self.name.as_str())?;
        s.write_integer(&Self::M_MODIFIED, self.modified)?;
        s.write_struct(
            &Self::M_SECURITY_GROUP_SETTINGS,
            &self.security_group_settings,
        )
    }
}

/// `CreateSecurityGroup`'s answer: the group that was created.
#[derive(Debug, Clone, Default)]
pub struct CreateSecurityGroupOutput {
    pub security_group: SecurityGroup,
}

impl CreateSecurityGroupOutput {
    pub const M_SECURITY_GROUP: Schema = member_schema(
        "com.amazonaws.wickr#CreateSecurityGroupResponse$securityGroup",
        SERVICE_NAMESPACE,
        "securityGroup",
        ShapeType::Structure,
        0,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.wickr#CreateSecurityGroupResponse",
            SERVICE_NAMESPACE,
            "CreateSecurityGroupResponse",
        ),
        ShapeType::Structure,
        &[&Self::M_SECURITY_GROUP],
    );
}

pub static CREATE_SECURITY_GROUP_OUTPUT_SCHEMA: &Schema = &CreateSecurityGroupOutput::SCHEMA;

impl SerializableStruct for CreateSecurityGroupOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_struct(&Self::M_SECURITY_GROUP, &self.security_group)
    }
}

/// `GetSecurityGroup`'s answer: the group the read reports.
#[derive(Debug, Clone, Default)]
pub struct GetSecurityGroupOutput {
    pub security_group: SecurityGroup,
}

impl GetSecurityGroupOutput {
    pub const M_SECURITY_GROUP: Schema = member_schema(
        "com.amazonaws.wickr#GetSecurityGroupResponse$securityGroup",
        SERVICE_NAMESPACE,
        "securityGroup",
        ShapeType::Structure,
        0,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.wickr#GetSecurityGroupResponse",
            SERVICE_NAMESPACE,
            "GetSecurityGroupResponse",
        ),
        ShapeType::Structure,
        &[&Self::M_SECURITY_GROUP],
    );
}

pub static GET_SECURITY_GROUP_OUTPUT_SCHEMA: &Schema = &GetSecurityGroupOutput::SCHEMA;

impl SerializableStruct for GetSecurityGroupOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_struct(&Self::M_SECURITY_GROUP, &self.security_group)
    }
}

/// `UpdateSecurityGroup`'s answer: the group as the update left it.
#[derive(Debug, Clone, Default)]
pub struct UpdateSecurityGroupOutput {
    pub security_group: SecurityGroup,
}

impl UpdateSecurityGroupOutput {
    pub const M_SECURITY_GROUP: Schema = member_schema(
        "com.amazonaws.wickr#UpdateSecurityGroupResponse$securityGroup",
        SERVICE_NAMESPACE,
        "securityGroup",
        ShapeType::Structure,
        0,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.wickr#UpdateSecurityGroupResponse",
            SERVICE_NAMESPACE,
            "UpdateSecurityGroupResponse",
        ),
        ShapeType::Structure,
        &[&Self::M_SECURITY_GROUP],
    );
}

pub static UPDATE_SECURITY_GROUP_OUTPUT_SCHEMA: &Schema = &UpdateSecurityGroupOutput::SCHEMA;

impl SerializableStruct for UpdateSecurityGroupOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_struct(&Self::M_SECURITY_GROUP, &self.security_group)
    }
}

/// `ListSecurityGroups`'s answer: one page of groups and the token the next page is asked
/// for with.
#[derive(Debug, Clone, Default)]
pub struct ListSecurityGroupsOutput {
    pub security_groups: Option<Vec<SecurityGroup>>,
    pub next_token: Option<String>,
}

impl ListSecurityGroupsOutput {
    pub const M_SECURITY_GROUPS: Schema = member_schema(
        "com.amazonaws.wickr#ListSecurityGroupsResponse$securityGroups",
        SERVICE_NAMESPACE,
        "securityGroups",
        ShapeType::List,
        0,
    );
    pub const M_NEXT_TOKEN: Schema = member_schema(
        "com.amazonaws.wickr#ListSecurityGroupsResponse$nextToken",
        SERVICE_NAMESPACE,
        "nextToken",
        ShapeType::String,
        1,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.wickr#ListSecurityGroupsResponse",
            SERVICE_NAMESPACE,
            "ListSecurityGroupsResponse",
        ),
        ShapeType::Structure,
        &[&Self::M_SECURITY_GROUPS, &Self::M_NEXT_TOKEN],
    );
}

pub static LIST_SECURITY_GROUPS_OUTPUT_SCHEMA: &Schema = &ListSecurityGroupsOutput::SCHEMA;

impl SerializableStruct for ListSecurityGroupsOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        // Both members are optional on this shape, so each is written only when it holds a
        // value — the derive's own split, kept so a listing's wire form is unchanged.
        if let Some(groups) = self.security_groups.as_ref() {
            s.write_list(&Self::M_SECURITY_GROUPS, &|items| {
                for group in groups {
                    items.write_struct(&Self::M_SECURITY_GROUPS, group)?;
                }
                Ok(())
            })?;
        }
        if let Some(token) = self.next_token.as_ref() {
            s.write_string(&Self::M_NEXT_TOKEN, token.as_str())?;
        }
        Ok(())
    }
}
