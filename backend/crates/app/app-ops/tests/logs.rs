//! Service tests for the panel log viewer and upload over fakes.

use std::sync::Arc;

use app_ops::logs::{LogPorts, LogService};
use domain_ops::fakes::{FakePanelLogUploader, InMemoryPanelLogStore};
use leaf_kernel::error::DomainError;

fn service() -> (
    LogService,
    Arc<InMemoryPanelLogStore>,
    Arc<FakePanelLogUploader>,
) {
    let store = Arc::new(InMemoryPanelLogStore::default());
    let uploader = Arc::new(FakePanelLogUploader::default());
    let service = LogService::new(LogPorts {
        store: store.clone(),
        uploader: uploader.clone(),
    });
    (service, store, uploader)
}

#[tokio::test]
async fn listing_reports_sizes_and_level_counts() {
    let (service, store, _) = service();
    let contents =
        "2026-12-18T10:00:00Z  INFO leaf: started\n2026-12-18T10:00:01Z ERROR leaf: failed\n";
    store.seed("panel.log", contents);
    store.seed("worker.log", "2026-12-18T10:00:00Z  WARN leaf: slow\n");

    let files = service.list().await.expect("lists");

    assert_eq!(files.len(), 2);
    assert_eq!(files[0].name().as_str(), "panel.log");
    assert_eq!(
        files[0].size_bytes(),
        u64::try_from(contents.len()).expect("size fits")
    );
    assert_eq!(files[0].level_counts().info, 1);
    assert_eq!(files[0].level_counts().error, 1);
    assert_eq!(files[1].name().as_str(), "worker.log");
    assert_eq!(files[1].level_counts().warning, 1);
}

#[tokio::test]
async fn tail_returns_the_most_recent_lines_and_rejects_bad_requests() {
    let (service, store, _) = service();
    let contents = (1..=10)
        .map(|number| format!("2026-12-18T10:00:00Z  INFO leaf: line {number}"))
        .collect::<Vec<_>>()
        .join("\n");
    store.seed("panel.log", &contents);

    let tail = service.tail("panel.log", Some(3)).await.expect("tail");
    assert_eq!(tail.name().as_str(), "panel.log");
    assert_eq!(tail.lines().len(), 3);
    assert!(tail.lines()[0].ends_with("line 8"), "{:?}", tail.lines());
    assert!(tail.lines()[2].ends_with("line 10"), "{:?}", tail.lines());

    let default_tail = service.tail("panel.log", None).await.expect("default tail");
    assert_eq!(default_tail.lines().len(), 10);

    for bad in [Some(0), Some(1001)] {
        let error = service
            .tail("panel.log", bad)
            .await
            .expect_err("an out-of-range line count is refused");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }
    let traversal = service
        .tail("../secret.log", None)
        .await
        .expect_err("a traversal name is refused");
    assert!(
        matches!(traversal, DomainError::Validation { .. }),
        "{traversal}"
    );
}

#[tokio::test]
async fn download_returns_the_whole_file_and_missing_files_are_not_found() {
    let (service, store, _) = service();
    let contents = "2026-12-18T10:00:00Z  INFO leaf: started\n";
    store.seed("panel.log", contents);

    let download = service.download("panel.log").await.expect("download");
    assert_eq!(download.name().as_str(), "panel.log");
    assert_eq!(
        String::from_utf8(download.contents().to_vec()).expect("utf8"),
        contents
    );

    let missing = service
        .download("missing.log")
        .await
        .expect_err("a missing file is not found");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
}

#[tokio::test]
async fn deleting_validates_every_name_before_removing_any_file() {
    let (service, store, _) = service();
    store.seed("panel.log", "one\n");
    store.seed("worker.log", "two\n");

    let refused = service
        .delete(&["panel.log".to_owned(), "../secret.log".to_owned()])
        .await
        .expect_err("a bad name refuses the whole selection");
    assert!(
        matches!(refused, DomainError::Validation { .. }),
        "{refused}"
    );
    assert_eq!(store.contents("panel.log").as_deref(), Some("one\n"));

    let empty = service.delete(&[]).await.expect_err("empty selection");
    assert!(matches!(empty, DomainError::Validation { .. }), "{empty}");

    let deleted = service
        .delete(&["panel.log".to_owned(), "missing.log".to_owned()])
        .await
        .expect("deletes");
    assert_eq!(deleted, 1);
    assert!(store.contents("panel.log").is_none());
    assert!(store.contents("worker.log").is_some());
}

#[tokio::test]
async fn upload_returns_the_link_and_a_failed_upload_leaves_the_log_unchanged() {
    let (service, store, uploader) = service();
    let contents = "2026-12-18T10:00:00Z  INFO leaf: started\n";
    store.seed("panel.log", contents);
    uploader.set_link("https://support.example/logs/42");

    let upload_result = service.upload("panel.log").await.expect("upload");
    assert_eq!(upload_result.name().as_str(), "panel.log");
    assert_eq!(upload_result.url(), "https://support.example/logs/42");
    let uploads = uploader.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].0, "panel.log");
    assert_eq!(uploads[0].1, contents.as_bytes());

    uploader.set_failure(Some("connection refused"));
    let error = service
        .upload("panel.log")
        .await
        .expect_err("the unreachable endpoint fails");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert_eq!(store.contents("panel.log").as_deref(), Some(contents));
}
