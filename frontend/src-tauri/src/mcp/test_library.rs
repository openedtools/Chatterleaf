//! A made-up library for the connector's tests. Nothing in it is real.

use sqlx::SqlitePool;

pub async fn memory() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    seed(&pool).await;
    pool
}

/// Fills a migrated or unmigrated pool with three folders' worth of fictional meetings.
pub async fn seed(pool: &SqlitePool) {
    sqlx::migrate!("./migrations").run(pool).await.unwrap();
    for (id, name) in [("f-garden", "Garden club"), ("f-band", "Band practice")] {
        sqlx::query("INSERT INTO folders (id, name, created_at, updated_at) VALUES (?, ?, 'x', 'x')")
            .bind(id)
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
    }
    // (id, title, created_at, folder, being deleted)
    let meetings = [
        ("m-seeds", "Seed swap planning", "2026-03-02T10:00:00+00:00", Some("f-garden"), false),
        ("m-compost", "Compost rota", "2026-03-09T10:00:00+00:00", Some("f-garden"), false),
        ("m-setlist", "Setlist for the fair", "2026-03-05T19:00:00+00:00", Some("f-band"), false),
        ("m-loose", "Quick idea about 100% recycled pots", "2026-03-10T08:00:00+00:00", None, false),
        ("m-gone", "Old tomato notes", "2026-03-11T08:00:00+00:00", Some("f-garden"), true),
    ];
    for (id, title, created, folder, gone) in meetings {
        sqlx::query(
            "INSERT INTO meetings (id, title, created_at, updated_at, folder_id, delete_requested_at) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(title)
        .bind(created)
        .bind(created)
        .bind(folder)
        .bind(gone.then_some("2026-03-12T00:00:00+00:00"))
        .execute(pool)
        .await
        .unwrap();
    }
    // (meeting, line, start seconds)
    let lines = [
        ("m-seeds", "Bring heirloom tomato seeds on Saturday.", 5.0),
        ("m-seeds", "Sam will print the swap labels.", 12.5),
        ("m-compost", "The compost bins need turning every Tuesday.", 3.0),
        ("m-setlist", "We open with the tomato song, then the slow one.", 8.0),
        ("m-gone", "Tomato blight notes from last year.", 2.0),
    ];
    for (n, (meeting, text, start)) in lines.into_iter().enumerate() {
        sqlx::query(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES (?, ?, ?, 'x', ?, ?)",
        )
        .bind(format!("t{n}"))
        .bind(meeting)
        .bind(text)
        .bind(start)
        .bind(start + 3.0)
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES ('m-compost', 'completed', 'x', 'x', ?)",
    )
    .bind(r###"{"markdown":"## Action items\n- Rotate the bins (Jo, every Tuesday)"}"###)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES ('m-setlist', '[]', 'Borrow a capo from the shop', 'x')",
    )
    .execute(pool)
    .await
    .unwrap();
}
