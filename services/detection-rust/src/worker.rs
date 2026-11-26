use std::thread;

use tokio::sync::{mpsc, oneshot};

use crate::config::Config;

use crate::inference::{InferenceError, InferenceService, PredictionResponse};

pub struct InferenceJob {
    pub image_bytes: Vec<u8>,

    pub response: oneshot::Sender<Result<PredictionResponse, InferenceError>>,
}

pub fn start_worker(config: Config) -> Result<mpsc::Sender<InferenceJob>, String> {
    // Maximum four queued inference jobs

    let (sender, mut receiver) = mpsc::channel::<InferenceJob>(4);

    // Startup notification channel

    let (ready_sender, ready_receiver) = std::sync::mpsc::channel::<Result<(), String>>();

    thread::Builder::new()
        .name("ncnn-inference-worker".into())
        .spawn(move || {
            // Create the model inside its owning thread

            let mut service = match InferenceService::new(&config) {
                Ok(service) => service,

                Err(error) => {
                    let _ = ready_sender.send(Err(error));

                    return;
                }
            };

            // Notify server that model is ready

            if ready_sender.send(Ok(())).is_err() {
                return;
            }

            // Process inference jobs sequentially

            while let Some(job) = receiver.blocking_recv() {
                // Skip abandoned requests

                if job.response.is_closed() {
                    continue;
                }

                let result = service.predict(&job.image_bytes);

                let _ = job.response.send(result);
            }

            println!("Inference worker stopped");
        })
        .map_err(|e| e.to_string())?;

    // Wait until model initialization finishes

    ready_receiver.recv().map_err(|e| e.to_string())??;

    Ok(sender)
}
