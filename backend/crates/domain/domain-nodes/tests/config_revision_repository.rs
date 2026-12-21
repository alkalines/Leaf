//! Contract suite for the node configuration revision repository.

use std::sync::Arc;

use domain_nodes::config_revision_repository::{
    NodeConfigRevisionRepository, RevisionSeed, run_contract,
};
use domain_nodes::fakes::InMemoryNodeConfigRevisionRepository;
use leaf_kernel::id::NodeId;

#[tokio::test]
async fn in_memory_revision_repository_honours_the_contract() {
    run_contract(|| async {
        let repository: Arc<dyn NodeConfigRevisionRepository> =
            Arc::new(InMemoryNodeConfigRevisionRepository::default());
        (
            repository,
            RevisionSeed {
                node: NodeId::new(),
                other_node: NodeId::new(),
            },
        )
    })
    .await;
}
