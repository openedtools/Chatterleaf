//! A small fictional library for tests and for running the app in development: a garden club and
//! its pond committee (Sam, Priya and Lou: benches, a tap, a seed swap). Its schema is made by applying the earlier desktop app's own schema files,
//! read from that app's folder, so it matches a real library exactly.
//!
//! Built only for tests and with the `sample` feature: the app itself cannot run migrations.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

pub const GARDEN: &str = "folder-garden-club";
pub const POND: &str = "folder-pond-watch";
pub const NEIGHBOURHOOD: &str = "folder-neighbourhood";
pub const POND_MEETING: &str = "meeting-pond-committee";
pub const PLANTING: &str = "meeting-planting-plan";
pub const SHOW_PREP: &str = "meeting-show-prep";
pub const LILY_PADS: &str = "meeting-lily-pads";
pub const HERON: &str = "meeting-heron";
pub const BEING_DELETED: &str = "meeting-old-duckweed";

/// Where the earlier app keeps its schema files
pub fn schema_files() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/src-tauri/migrations")
}

/// Creates the sample library at `path`, which must not exist yet
pub async fn create(path: &Path) -> Result<()> {
    if path.exists() {
        return Err(anyhow!(
            "{} already exists; the sample is only written to a new file.",
            path.display()
        ));
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(path).create_if_missing(true))
        .await?;
    let migrator = Migrator::new(schema_files())
        .await
        .context("reading the earlier app's schema files")?;
    migrator.run(&pool).await.context("applying the schema")?;

    let mut tx = pool.begin().await?;
    for (id, name) in [(GARDEN, "Garden Club"), (NEIGHBOURHOOD, "Neighbourhood"), (POND, "Pond Watch")] {
        sqlx::query("INSERT INTO folders (id, name, created_at, updated_at) VALUES (?, ?, '2026-01-02T09:00:00Z', '2026-01-02T09:00:00Z')")
            .bind(id)
            .bind(name)
            .execute(&mut *tx)
            .await?;
    }
    for (id, name) in [("person-sam", "Sam"), ("person-priya", "Priya"), ("person-lou", "Lou")] {
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?, ?, '2026-01-02T09:00:00Z', '2026-01-02T09:00:00Z')")
            .bind(id)
            .bind(name)
            .execute(&mut *tx)
            .await?;
    }

    // Id, title, when, folder, when its deletion was asked for
    type Row<'a> = (&'a str, &'a str, &'a str, Option<&'a str>, Option<&'a str>);
    let meetings: [Row; 6] = [
        (POND_MEETING, "Pond committee", "2026-11-12T10:00:00Z", Some(GARDEN), None),
        (PLANTING, "Planting plan", "2026-10-29T18:15:00Z", Some(GARDEN), None),
        (SHOW_PREP, "Show prep", "2026-10-15T17:30:00Z", Some(GARDEN), None),
        // The older way times were stored: a space, no offset
        (HERON, "Heron sighting follow-up", "2026-08-05 16:30:00", None, None),
        (LILY_PADS, "Lily pad survey", "2026-07-19T08:45:00Z", Some(POND), None),
        (
            BEING_DELETED,
            "Old duckweed notes",
            "2026-09-01T12:00:00Z",
            Some(POND),
            Some("2026-09-02T12:00:00Z"),
        ),
    ];
    for (id, title, at, folder, deleting) in meetings {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_id, delete_requested_at) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(id)
            .bind(title)
            .bind(at)
            .bind(at)
            .bind(folder)
            .bind(deleting)
            .execute(&mut *tx)
            .await?;
    }

    let slots = [
        (POND_MEETING, "S1", Some("person-sam")),
        (POND_MEETING, "S2", Some("person-priya")),
        (POND_MEETING, "S3", Some("person-lou")),
        (PLANTING, "S1", Some("person-lou")),
        // A speaker nobody named yet
        (HERON, "S1", None),
    ];
    for (meeting, key, person) in slots {
        sqlx::query(
            "INSERT INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES (?, ?, ?, ?, '2026-01-02T09:00:00Z')",
        )
        .bind(format!("{meeting}-{key}"))
        .bind(meeting)
        .bind(key)
        .bind(person)
        .execute(&mut *tx)
        .await?;
    }

    let lines: &[(&str, f64, f64, &str, &str)] = &[
        (
            POND_MEETING,
            0.0,
            134.0,
            "S1",
            "Right, shall we get started? A quick pond committee check-in.",
        ),
        (
            POND_MEETING,
            134.0,
            337.0,
            "S2",
            "First up, the benches. I think two would be a good number, placed by the pond.",
        ),
        (POND_MEETING, 337.0, 430.0, "S3", "Agreed. Let's go with two benches then."),
        // Stored out of order on purpose: the transcript is read in time order
        (
            POND_MEETING,
            746.0,
            903.0,
            "S2",
            "Next, the water tap by the gate. It's still leaking, so we should get it fixed.",
        ),
        (POND_MEETING, 430.0, 746.0, "S1", "Great, decision made: two benches."),
        (
            POND_MEETING,
            903.0,
            940.0,
            "S1",
            "I can't do it myself, so Priya, could you arrange the repair?",
        ),
        (
            POND_MEETING,
            940.0,
            1211.0,
            "S2",
            "Yes, I'll get a quote from the usual plumber and book it in.",
        ),
        (
            POND_MEETING,
            1211.0,
            1265.0,
            "S3",
            "And the seed swap: are we happy with the second Saturday of March?",
        ),
        (POND_MEETING, 1265.0, 1288.0, "S1", "That works for me."),
        (POND_MEETING, 1288.0, 1330.0, "S2", "Yes, let's set it for Saturday 8 March."),
        (POND_MEETING, 1330.0, 1920.0, "S3", "Perfect. I'll take care of the organising."),
        (
            PLANTING,
            0.0,
            480.0,
            "S1",
            "The north beds get the tomatoes again, the south beds go to beans.",
        ),
        (
            PLANTING,
            480.0,
            1100.0,
            "mic",
            "Then the marigolds along the edges, to keep the pests down.",
        ),
        (PLANTING, 1100.0, 1680.0, "system", "Sounds good. Compost goes on in February."),
        (SHOW_PREP, 0.0, 2640.0, "mic", "Tables by the door, the long marrows at the back."),
        (
            HERON,
            0.0,
            300.0,
            "S1",
            "The heron came back twice this week, early in the morning.",
        ),
        (LILY_PADS, 0.0, 540.0, "mic", "East side first, then the reeds by the bench."),
        (BEING_DELETED, 0.0, 3.0, "mic", "This meeting is waiting to be deleted."),
    ];
    for (i, (meeting, start, end, speaker, text)) in lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(format!("line-{i:02}"))
        .bind(meeting)
        .bind(text)
        .bind("2026-01-02T09:00:00Z")
        .bind(start)
        .bind(end)
        .bind(end - start)
        .bind(speaker)
        .execute(&mut *tx)
        .await?;
    }

    let pond_summary = "A short meeting to agree next steps for the pond area, including seating, a tap repair and a spring seed swap.\n\n## Decisions\n\n- Buy two benches for the pond.\n- Fix the water tap by the gate.\n- Seed swap on the second Saturday of March.\n\n## Action items\n\n- [ ] **Sam**: Research and order two benches.\n- [ ] **Priya**: Arrange the tap repair by the gate.\n- [ ] **Lou**: Organise the seed swap for 8 March.";
    let summaries: [(&str, &str, Option<String>, Option<String>); 2] = [
        (
            POND_MEETING,
            "completed",
            Some(serde_json::json!({ "markdown": pond_summary }).to_string()),
            None,
        ),
        // A new summary is being made: the earlier one waits in the backup and is the one shown
        (
            LILY_PADS,
            "processing",
            None,
            Some(serde_json::json!({ "markdown": "Counted 42 lily pads on the east side." }).to_string()),
        ),
    ];
    for (meeting, status, result, backup) in summaries {
        sqlx::query(
            "INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result, result_backup)
             VALUES (?, ?, '2026-11-12T11:00:00Z', '2026-11-12T11:00:00Z', ?, ?)",
        )
        .bind(meeting)
        .bind(status)
        .bind(result)
        .bind(backup)
        .execute(&mut *tx)
        .await?;
    }

    let notes = "- Benches: look for sturdy, weather-resistant options.\n- Tap: Priya to check with the usual plumber.\n- Seed swap: 8 March, book the shed and add it to the calendar.";
    sqlx::query(
        "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, '[]', ?, '2026-11-12T11:00:00Z')",
    )
    .bind(POND_MEETING)
    .bind(notes)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    pool.close().await;
    Ok(())
}
