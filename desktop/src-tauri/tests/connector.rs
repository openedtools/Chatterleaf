//! The built program started as Claude Desktop starts it (`--mcp`), on the sample library.
#![cfg(feature = "sample")]

use chatterleaf_lib::connector::{test, Setup};

#[tokio::test]
async fn the_program_answers_as_the_connector() {
    let dir = tempfile::tempdir().unwrap();
    chatterleaf_lib::sample::create(&dir.path().join("meeting_minutes.sqlite")).await.unwrap();
    let setup = Setup::new(env!("CARGO_BIN_EXE_chatterleaf").into(), dir.path(), true);
    let tested = test(&setup).await;
    assert!(tested.ok, "{tested:?}");
    assert_eq!(tested.tools, 4);
    assert_eq!(tested.meetings, Some(5), "every meeting not being deleted");

    // Without a library it still answers, and says so
    let empty = tempfile::tempdir().unwrap();
    let tested = test(&Setup::new(env!("CARGO_BIN_EXE_chatterleaf").into(), empty.path(), true)).await;
    assert!(!tested.ok && tested.message.contains("No Chatterleaf library"), "{tested:?}");
}
