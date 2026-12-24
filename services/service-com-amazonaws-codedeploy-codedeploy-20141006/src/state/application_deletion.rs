// SPDX-License-Identifier: CC0-1.0

//! What leaves this store with an APPLICATION.
//!
//! "Deleting an application also deletes the deployment groups and the deployment records
//! associated with it" — the delete cascades over everything the application OWNS
//! (<https://docs.aws.amazon.com/codedeploy/latest/userguide/applications-delete.html>), so a
//! read addressed to any of it afterwards is a read of something CodeDeploy no longer holds:
//! `GetApplication`, `GetDeploymentGroup` and `ListDeployments` refuse the name, and
//! `GetDeployment` refuses each deployment that ran under it.
//!
//! The deployment groups go with the application because the application record OWNS them
//! ([`super::Application::deployment_groups`]); the deployment records are kept in the store's
//! own deployment index, keyed by the id CodeDeploy minted, so they have to be removed here —
//! which is what [`ComAmazonawsCodedeployCodedeploy20141006State::delete_application`] is.
//!
//! What does NOT go with it: the account's record of having HELD the name
//! ([`ComAmazonawsCodedeployCodedeploy20141006State::held_application_names`]), which is what
//! lets the batch read of an application's deployment groups tell a name this account once held
//! from a name it has never held ([`super::batch_application_refusal`]); and the archives a
//! deployment left on a host, which are that host's state rather than a record of this service.

use super::ComAmazonawsCodedeployCodedeploy20141006State;

impl ComAmazonawsCodedeployCodedeploy20141006State {
    /// Remove the application `name` and everything it owns — its deployment groups and its
    /// deployment records — answering the managed Auto Scaling hooks the groups that went with
    /// it had installed, oldest group first.
    ///
    /// The hooks are ANSWERED rather than removed here: each lives on the Auto Scaling group it
    /// was installed on, in the store that service writes, so the caller removes them with this
    /// store unlocked ([`super::managed_hooks`]).
    ///
    /// Removing an application this store does not hold removes nothing and answers no hooks:
    /// `DeleteApplication` models no does-not-exist error, so a name CodeDeploy no longer holds
    /// is already in the state the delete asks for.
    pub fn delete_application(&mut self, name: &str) -> Vec<(String, String)> {
        let Some(application) = self.applications.remove(name) else {
            return Vec::new();
        };
        self.application_order.retain(|stored| stored != name);

        // The deployment records of the application, by the index that names them in creation
        // order, so the removal walks the ids this store knows rather than the whole map.
        let deployments = &self.deployments;
        let ran_under_it: Vec<String> = self
            .deployment_order
            .iter()
            .filter(|id| {
                deployments
                    .get(*id)
                    .is_some_and(|deployment| deployment.application_name == name)
            })
            .cloned()
            .collect();
        for id in &ran_under_it {
            self.deployments.remove(id);
        }
        self.forget_deployments(&ran_under_it);

        // Every managed hook the groups this application owned had installed: the groups are
        // gone with the application, so the hooks they kept on their Auto Scaling groups go
        // with them too.
        application
            .deployment_group_order
            .iter()
            .filter_map(|group| application.deployment_groups.get(group))
            .flat_map(|group| {
                let mut hooks =
                    super::managed_hooks::hook_pairs(&group.auto_scaling_launch_hooks);
                hooks.extend(super::managed_hooks::hook_pairs(
                    &group.auto_scaling_termination_hooks,
                ));
                hooks
            })
            .collect()
    }
}
