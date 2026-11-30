#[tokio::main]
async fn main() -> kladde_server::Startup<()> {
    kladde_server::run().await
}
