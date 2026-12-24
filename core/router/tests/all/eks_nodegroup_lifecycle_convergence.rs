// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove a managed node group's post-create lifecycle over the ASSEMBLED emulator: the
//! create settling from `CREATING` to `ACTIVE`, `UpdateNodegroupConfig` answering with an
//! `Update` that runs `InProgress` and reports `Successful` while the group returns to `ACTIVE`
//! carrying the new `scalingConfig`, and `DeleteNodegroup` leaving `DELETING` and then the
//! modelled not-found — with every size the node group reports backed by the Auto Scaling group
//! that really holds its instances.
//!
//! Every rule it held is stated and spanned elsewhere, each over a table rather than over the
//! one estate this file stood up:
//! [`crate::eks_nodegroup_nodes_join_the_cluster_api`] owns the capacity half on the assembled
//! emulator — the Auto Scaling group a node group reports, the instances it really holds as the
//! cluster's nodes at the size it was created with and at every size it is changed to, the
//! delete refused while the cluster still has node groups attached, and the nodes leaving when
//! it is finally deleted — and the owning service crate pins the control-plane half over the
//! forms it generalises over
//! (`service-com-amazonaws-eks-awswesleyfrontend/tests/all/nodegroup_lifecycle.rs` for what a
//! create and a read report, `.../nodegroup_config_update.rs` for the `Update` an asynchronous
//! change answers with, `.../nodegroup_teardown_sequence.rs` for the removal and the not-found
//! that follows it, and `.../owed_move_settlement.rs` for the span each owed move falls due in).
//! So what this file held was a second driving of those rules.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of rules
//! the owning suites already span is where that reach is bought most cheaply. It asserts
//! nothing, on purpose.
