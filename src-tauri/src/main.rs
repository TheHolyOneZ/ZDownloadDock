#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    if let Some(ended) = zdd_archive::serve_if_asked() {
        return ended;
    }
    #[cfg(unix)]
    if let Some(ended) = as_command() {
        return ended;
    }
    if zdd_api::host::asked_by_a_browser(std::env::args().skip(1)) {
        let Some(data) = zdd_api::data_folder() else { return ExitCode::FAILURE };
        return if zdd_api::host::run(&data).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    zdownloaddock_lib::run();
    ExitCode::SUCCESS
}

#[cfg(unix)]
fn as_command() -> Option<ExitCode> {
    use std::os::unix::process::CommandExt;

    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != "zdd" {
        return None;
    }
    let tool = std::env::current_exe().ok()?.parent()?.join("zdd");
    let error = std::process::Command::new(tool).args(arguments).exec();
    eprintln!("The zdd command did not start: {error}");
    Some(ExitCode::FAILURE)
}
