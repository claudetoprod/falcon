use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(falcon_plugin_window::run_child())
}
