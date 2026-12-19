fn main() -> std::process::ExitCode {
    // Wave 1 explicitly selects ring, which does not provide post-quantum groups.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let code = rt.block_on(toolbench::cli::run());
    rt.shutdown_background();
    std::process::ExitCode::from(code)
}
