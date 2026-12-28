// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a SEQUENCE whose every relationship a named
//! sibling pins in depth.
//!
//! What it held: the whole flow a client deploys a workload with, driven as one sequence —
//! create the cluster and the node group, apply a namespace, a ConfigMap and a Deployment,
//! expose it with a ClusterIP Service, and fetch that Service from a second pod by its
//! cluster-local DNS name — asserting at each stage that the stage had settled and that the
//! objects agree with one another.
//!
//! Where each of those relationships is asserted now, in the depth its own suite gives it: the
//! lifecycle spans by [`crate::eks_nodegroup_lifecycle_convergence`], the node a group registers
//! by [`crate::eks_nodegroup_nodes_join_the_cluster_api`], a pod's address inside one of the
//! cluster's own subnet blocks by [`crate::eks_pod_address_is_a_vpc_subnet_address`], a Service's
//! `EndpointSlice` reporting exactly the ready pod by [`crate::eks_service_endpoint_slices`], the
//! Service's own `spec.clusterIP` inside the advertised block by
//! [`crate::eks_cluster_default_service_cidr`] and [`crate::eks_service_endpoints`], and the
//! projection of a ConfigMap volume onto a document root a container then serves — over more keys,
//! more paths and bytes that are not ASCII — by
//! [`crate::eks_config_map_volume_is_served_through_its_service`], which also drives the
//! cluster-local DNS fetch from a second pod. The sequence this file added over them is the one
//! part no assertion of its own carried.
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A driving whose every relationship a sibling already pins deeper is
//! where that reach is bought most cheaply. The file stays because `automod` declares one module
//! per `.rs` file beside it and the tooling that emptied this one cannot remove a file; the next
//! change to touch this directory should delete it.
