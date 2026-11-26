mod config;
mod ffi;
mod inference;
mod metadata;
mod ncnn;
mod postprocessing;
mod preprocessing;

mod api;
mod metrics;
mod worker;

use std::ffi::CStr;
use std::sync::Arc;

use config::Config;

use metrics::Metrics;

use api::{AppState, create_router};

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), String> {
    println!("==========================");
    println!("Where-Wolf E3");
    println!("Rust NCNN Detection API");
    println!("==========================");

    // Display NCNN version

    let version = unsafe {
        let ptr = ffi::ncnn_version();

        if ptr.is_null() {
            return Err("Unable to read NCNN version".into());
        }

        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    };

    println!("NCNN version: {}", version);

    // Initialize application configuration

    let config = Config::from_env()?;

    // Initialize metrics

    let metrics = Arc::new(Metrics::new());

    // Initialize NCNN inference worker

    let worker = worker::start_worker(config.clone())?;

    // Create shared application state

    let state = AppState { worker, metrics };

    // Initialize API router

    let app = create_router(state);

    // Start TCP listener

    let address = format!("{}:{}", config.host, config.port);

    let listener = tokio::net::TcpListener::bind(&address)
        .await
        .map_err(|e| e.to_string())?;

    println!("\nServer started successfully");

    println!("Service: {}", config::SERVICE_NAME);

    println!("Backend: {}", config::MODEL_BACKEND);

    println!("Listening on: http://{}", address);

    // Run HTTP server

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;

            println!("\nShutdown requested");
        })
        .await
        .map_err(|e| e.to_string())?;

    Ok(())
}
