#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tokreef::bootstrap::run().await
}
