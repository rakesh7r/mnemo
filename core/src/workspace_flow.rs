use crate::{
    import::ImportPlan,
    knowledge::Kind,
    rediscover::{DAY_MS, DORMANT_DAYS},
    store::{tests::TestDirectory, Store},
    types::now,
};
use std::sync::atomic::AtomicBool;

#[test]
fn workspace_end_to_end_import_board_rediscover_restart_and_delete() {
    let directory = TestDirectory::new();
    let mut store = Store::open(&directory.db()).unwrap();
    let data=br#"{"schema_version":1,"conversations":[
      {"provider":"chatgpt","title":"Local design","messages":[{"role":"user","content":"A fixture roadmap"}]},
      {"provider":"claude","title":"Other design","messages":[{"role":"assistant","content":"A fixture alternative"}]},
      {"provider":"gemini","title":"Review","messages":[{"role":"user","content":"A fixture decision"}]}
    ]}"#;
    let plan = ImportPlan::parse(data).unwrap();
    let fingerprint = plan.preview().fingerprint.clone();
    assert_eq!(
        plan.commit(&mut store, &fingerprint, &AtomicBool::new(false))
            .unwrap(),
        3
    );
    while let Some(job) = store.claim_index_job(now()).unwrap() {
        store.index_keyword_job(&job).unwrap();
    }
    let hits = store.search_keywords("fixture", 0, 20).unwrap();
    assert_eq!(hits.len(), 3);
    let board = store.create_board("Roadmap", "", "blue").unwrap();
    for result in &hits {
        store
            .set_board_membership(&board, &result.conversation_id, true)
            .unwrap();
    }
    let plan = store
        .add_manual_item(&board, Kind::Plan, "Follow up", "Review decision")
        .unwrap();
    assert_eq!(
        store.search_board(&board, "decision", None).unwrap().notes[0]
            .item
            .id,
        plan
    );
    let future = now() + 15 * DAY_MS;
    assert_eq!(
        store.rediscovery(future, DORMANT_DAYS).unwrap().dormant[0]
            .item_id
            .as_deref(),
        Some(plan.as_str())
    );
    drop(store);

    let mut store = Store::open(&directory.db()).unwrap();
    assert_eq!(store.board_conversations(&board).unwrap().len(), 3);
    assert_eq!(store.board_items(&board).unwrap()[0].id, plan);
    let source = &hits[0].conversation_id;
    store.delete_conversation(source).unwrap();
    assert_eq!(store.search_keywords("fixture", 0, 20).unwrap().len(), 2);
    store.delete_all().unwrap();
    assert!(store.list_boards(false).unwrap().is_empty());
    assert!(store
        .rediscovery(future, DORMANT_DAYS)
        .unwrap()
        .dormant
        .is_empty());
}
