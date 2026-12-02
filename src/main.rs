use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.len() >= 3 {
        match args[1].as_str() {
            "__protocol" => {
                let id = args[2].clone();
                let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
                runtime.block_on(app::protocols::run(&id));
                return ExitCode::SUCCESS;
            }
            "__worker" => {
                let _ = hyper_plugin_worker::run_path(&args[2]);
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }

    app::configure().run()
}
