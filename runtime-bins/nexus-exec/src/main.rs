use ciu_spec::{compute_identity, load_from_file};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process;

#[derive(Parser)]
#[command(
    name = "nexus-exec",
    version = "0.1.0",
    about = "NEXUS Ω Execution Engine"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Validate a CIU specification
    Validate { file: PathBuf },
    /// Inspect a CIU (pretty print + identity)
    Inspect { file: PathBuf },
    /// Compute the content-addressed identity of a CIU
    Hash { file: PathBuf },
    /// Run a CIU (Phase 1 skeleton — not yet fully implemented)
    Run { file: PathBuf },
    /// Print the current platform backend's capabilities as JSON
    Capabilities,
}

fn main() {
    tracing_subscriber::fmt::init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Validate { file } => match load_from_file(&file) {
            Ok(_) => {
                println!("OK: {} is a valid CIU v0.1", file.display());
            }
            Err(e) => {
                eprintln!("ERROR: {}", e);
                process::exit(1);
            }
        },
        Commands::Inspect { file } => match load_from_file(&file) {
            Ok(ciu) => match compute_identity(&ciu) {
                Ok(id) => {
                    println!("Identity: {}", id);
                    println!("Name: {:?}", ciu.identity.name);
                    println!("Executable: {}", ciu.execution.executable);
                    println!("Type: {:?}", ciu.execution.r#type);
                    println!(
                        "Rootfs: {:?} ({})",
                        ciu.filesystem.root.r#type, ciu.filesystem.root.content_id
                    );
                }
                Err(e) => {
                    eprintln!("ERROR computing identity: {}", e);
                    process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("ERROR: {}", e);
                process::exit(1);
            }
        },
        Commands::Hash { file } => match load_from_file(&file) {
            Ok(ciu) => match compute_identity(&ciu) {
                Ok(id) => println!("{}", id),
                Err(e) => {
                    eprintln!("ERROR: {}", e);
                    process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("ERROR: {}", e);
                process::exit(1);
            }
        },
        Commands::Capabilities => match execution::backends::default_backend() {
            Some(backend) => {
                let caps = execution::PlatformBackend::capabilities(backend.as_ref());
                println!(
                    "{}",
                    serde_json::to_string_pretty(&caps).expect("serialize capabilities")
                );
            }
            None => {
                eprintln!("ERROR: no execution backend available on this platform");
                process::exit(3);
            }
        },
        Commands::Run { file } => match load_from_file(&file) {
            Ok(ciu) => {
                let id = compute_identity(&ciu).expect("identity");
                println!("[nexus-exec] Identity: {}", id);
                println!("[nexus-exec] Pipeline: Validation ✓ → Canonical ✓ → Identity ✓");
                println!("[nexus-exec] Remaining stages (Namespace, FS, Seccomp, Exec) not yet implemented in M1");
                println!("[nexus-exec] Refusing to start workload until Isolation Engine is complete (fail-closed)");
                process::exit(2);
            }
            Err(e) => {
                eprintln!("ERROR: {}", e);
                process::exit(1);
            }
        },
    }
}
