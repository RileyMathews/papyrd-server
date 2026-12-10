pub fn signal() -> impl Future<Output = ()> {
    #[cfg(unix)]
    let wait = {
        use tokio::signal::unix::{SignalKind, signal};

        let mut ctrl_c = signal(SignalKind::interrupt()).expect("failed to install SIGINT handler");
        let mut terminate =
            signal(SignalKind::terminate()).expect("failed to install SIGTERM handler");
        async move {
            tokio::select! {
                _ = ctrl_c.recv() => {},
                _ = terminate.recv() => {},
            }
        }
    };

    #[cfg(not(unix))]
    let wait = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    async move {
        wait.await;
        tracing::info!("shutdown signal received");
    }
}
