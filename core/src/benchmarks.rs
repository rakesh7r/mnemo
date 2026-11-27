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
