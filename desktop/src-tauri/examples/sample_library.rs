//! Writes the fictional sample library into a folder, for running the app in development:
//!   cargo run --example sample_library --features sample -- <folder>
//! then start the app with CHATTERLEAF_DATA_DIR=<folder>.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("usage: sample_library <folder>"))?;
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(chatterleaf_lib::data_dir::DATABASE_FILE);
    chatterleaf_lib::sample::create(&path).await?;
    println!("Sample library written to {}", path.display());
    Ok(())
}
