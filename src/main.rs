use std::process::ExitCode;

fn main() -> laravel::Result<ExitCode> {
    Ok(papyrd::app::configure()?.run())
}
