use crate::conversations::tests::turn;
use crate::search::SearchFilter;
use crate::store::{tests::TestDirectory, Store};
use crate::types::Provider;
use crate::vectors::{write_vector, DIMENSIONS};
use std::time::Instant;

#[test]
#[ignore = "run through scripts/benchmark.sh"]
fn benchmark_10k() {
    let directory = TestDirectory::new();
    let mut store = Store::open(&directory.db()).unwrap();
    let seed = Instant::now();
    for conversation in 0..1_000 {
        let messages: Vec<_> = (0..10)
            .map(|message| turn(&format!(
                "compilation diagnose fixture-{conversation}-{message}: consider dependency resolution, Swift bridge linking, feature flags, vector ranking or release requirements. Synthetic benchmark record."
            )))
            .collect();
        store
            .create_conversation(
                Provider::Chatgpt,
                "Synthetic build investigation",
                &messages,
            )
            .unwrap();
    }
    let mut query_vector = [0.0_f32; DIMENSIONS];
    query_vector[0] = 1.0;
    let mut indexed = 0;
    while let Some(job) = store.claim_index_job(0).unwrap() {
        store.index_keyword_job(&job).unwrap();
        let mut vector = [0.0; DIMENSIONS];
        vector[indexed % DIMENSIONS] = 1.0;
        let id = store
            .db
            .query_row(
                "SELECT rowid FROM chunks WHERE message_id = ?1",
                [&job.message_id],
                |row| row.get(0),
            )
            .unwrap();
        write_vector(&store.db, id, &vector).unwrap();
        indexed += 1;
    }
    assert_eq!(indexed, 10_000);
    println!(
        "Seeded {indexed} chunks and synthetic vectors in {:.2}s",
        seed.elapsed().as_secs_f64()
    );
    let filter = SearchFilter::default();
    for (label, vector) in [
        ("Keyword", None),
        ("Hybrid synthetic vectors", Some(query_vector.as_slice())),
    ] {
        let queries = [
            "compilation",
            "vector ranking",
            "Swift bridge",
            "release requirements",
        ];
        let mut samples = Vec::with_capacity(100);
        for index in 0..110 {
            let now = Instant::now();
            let results = store
                .search(queries[index % queries.len()], vector, &filter, 0, 20)
                .unwrap();
            let elapsed = now.elapsed().as_secs_f64() * 1_000.0;
            assert_eq!(results.len(), 20);
            if index >= 10 {
                samples.push(elapsed);
            }
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{label}: samples {}, p50 {:.2} ms, p95 {:.2} ms",
            samples.len(),
            samples[49],
            samples[94]
        );
    }
}

#[test]
#[ignore = "run through scripts/benchmark.sh workspace"]
fn benchmark_workspace() {
    use crate::{
        knowledge::Kind,
        rediscover::{DAY_MS, DORMANT_DAYS},
        types::now,
    };
    let directory = TestDirectory::new();
    let mut store = Store::open(&directory.db()).unwrap();
    let mut boards = Vec::new();
    for index in 0..100 {
        let board = store
            .create_board(&format!("Board {index}"), "Benchmark fixture", "blue")
            .unwrap();
        store
            .add_manual_item(&board, Kind::Plan, "Long-term plan", "Synthetic content")
            .unwrap();
        store
            .add_manual_item(&board, Kind::Task, "Follow-up", "Synthetic content")
            .unwrap();
        for chat in 0..10 {
            let id = store
                .create_conversation(
                    Provider::Chatgpt,
                    &format!("Conversation {index}-{chat}"),
                    &vec![turn("Synthetic shared roadmap and keyword sample"); 10],
                )
                .unwrap();
            store.set_board_membership(&board, &id, true).unwrap();
        }
        boards.push(board);
    }
    // Populate the same SQLite schema in bulk to keep fixture setup separate from the timed queries.
    store
        .db
        .execute_batch(
            "BEGIN;
         INSERT INTO chunks(message_id,revision,chunk_index,start_offset,end_offset,text,model_id)
           SELECT id,revision,0,0,length(content),content,'keyword' FROM messages;
         INSERT INTO chunk_fts(rowid,text,title)
           SELECT ch.rowid,ch.text,c.title FROM chunks ch JOIN messages m ON m.id=ch.message_id
             JOIN conversations c ON c.id=m.conversation_id;
         UPDATE index_jobs SET state='waiting_model';
         COMMIT;",
        )
        .unwrap();
    assert_eq!(
        store
            .db
            .query_row("SELECT count(*) FROM chunks", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        10_000
    );
    let clock = now() + 15 * DAY_MS;
    let mut list = Vec::new();
    let mut detail = Vec::new();
    let mut rediscover = Vec::new();
    for run in 0..110 {
        let id = &boards[run % boards.len()];
        let start = Instant::now();
        assert_eq!(store.list_boards(false).unwrap().len(), 100);
        let list_elapsed = start.elapsed();
        let start = Instant::now();
        assert_eq!(store.board_overview(id).unwrap().conversation_count, 10);
        assert_eq!(store.board_conversations(id).unwrap().len(), 10);
        assert_eq!(store.board_items(id).unwrap().len(), 2);
        assert_eq!(store.board_tasks(id, false).unwrap().len(), 1);
        assert_eq!(store.board_timeline(id, None).unwrap().len(), 22);
        assert!(store.board_pins(id).unwrap().is_empty());
        let detail_elapsed = start.elapsed();
        let start = Instant::now();
        let items = store.rediscovery(clock, DORMANT_DAYS).unwrap();
        assert_eq!(items.dormant.len(), 10);
        assert_eq!(items.tasks.len(), 10);
        let rediscovery_elapsed = start.elapsed();
        if run >= 10 {
            list.push(list_elapsed);
            detail.push(detail_elapsed);
            rediscover.push(rediscovery_elapsed);
        }
    }
    for (name, mut samples) in [
        ("Board list", list),
        ("Board detail", detail),
        ("Rediscover keyword mode", rediscover),
    ] {
        samples.sort();
        println!(
            "{name}: samples {}, p50 {:.3} ms, p95 {:.3} ms",
            samples.len(),
            samples[49].as_secs_f64() * 1000.0,
            samples[94].as_secs_f64() * 1000.0
        );
    }
}
