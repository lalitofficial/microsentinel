# GKE cluster + Artifact Registry for the surveillance platform.
# Usage:
#   cd infra/terraform
#   terraform init
#   terraform apply -var project_id=my-gcp-project

resource "google_artifact_registry_repository" "images" {
  location      = var.region
  repository_id = "surveillance"
  description   = "Container images for the surveillance platform"
  format        = "DOCKER"
}

resource "google_container_cluster" "primary" {
  name     = var.cluster_name
  location = var.region

  # Manage node pools separately for lifecycle control.
  remove_default_node_pool = true
  initial_node_count       = 1

  release_channel {
    channel = "REGULAR"
  }

  workload_identity_config {
    workload_pool = "${var.project_id}.svc.id.goog"
  }
}

resource "google_container_node_pool" "primary_nodes" {
  name     = "primary"
  location = var.region
  cluster  = google_container_cluster.primary.name

  node_count = var.node_count

  node_config {
    machine_type = var.machine_type
    oauth_scopes = ["https://www.googleapis.com/auth/cloud-platform"]
    labels = {
      part-of = "surveillance"
    }
  }

  management {
    auto_repair  = true
    auto_upgrade = true
  }
}
