#![forbid(unsafe_code)]

#[laravel::main]
async fn main() -> laravel::Result<()> {
    app::app::create().run().await
}
