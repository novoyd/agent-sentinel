use agent_sentinel::{build_app, state};

#[tokio::main]
async fn main() {
    let app_state = state::new_app_state();
    let app = build_app(app_state);

    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(3000);
    let bind_addr = format!("127.0.0.1:{port}");

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .unwrap_or_else(|_| panic!("Failed to bind to {}", bind_addr));

    println!("Agent Sentinel running at http://{}", bind_addr);

    axum::serve(listener, app).await.expect("Server failed");
}
