#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use crate::Gui;
    use common::logging::LogLevel::*;
    use common::logging::{FileSink, Logger, TerminalSink, DEFAULT_MAX_ARCHIVED_LOGS};
    use common::r_log;
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let internal_data_path = app.internal_data_path();
    if let Some(path) = &internal_data_path {
        let log_path = path.join("rektal_gui.log");
        if let Some(log_path) = log_path.to_str() {
            Logger::global().add_sink(Box::new(FileSink::new(log_path, DEFAULT_MAX_ARCHIVED_LOGS)));
        }
    }
    Logger::global().add_sink(Box::new(TerminalSink { cli_prompt: None }));

    match internal_data_path {
        Some(path) => {
            if super::ANDROID_CONFIG_DIR.set(path.join("config")).is_err() {
                r_log!(Error, "Android config directory was already initialized");
            }
        }
        None => r_log!(Error, "Android internal data directory is unavailable"),
    }

    let mut options = eframe::NativeOptions::default();
    options.event_loop_builder = Some(Box::new(move |builder| {
        builder.with_android_app(app);
    }));

    r_log!(Info, "Starting R.E.K.T.A.L. on Android");
    if let Err(error) = eframe::run_native(
        "R.E.K.T.A.L.",
        options,
        Box::new(|cc| Ok(Box::new(Gui::new(cc.egui_ctx.clone())))),
    ) {
        r_log!(Error, "Failed to start Android GUI: {}", error);
    }
}

/// Parses CLI command-line arguments to extract an auto-connect target address (`-c`, `--connect`, `-conn`).
///
/// # Returns
/// `Option<String>` containing the server target address if supplied in CLI arguments.
pub fn parse_args() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let mut iter = args.iter();

    while let Some(arg) = iter.next() {
        if arg == "-c" || arg == "--connect" || arg == "-conn" {
            if let Some(target) = iter.next() {
                return Some(target.clone());
            }
        }
    }
    None
}
