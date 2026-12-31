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
    /// Validate an OCI bundle directory (config.json + rootfs); execution not included
    OciValidate { bundle: PathBuf },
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
        Commands::OciValidate { bundle } => match oci::validate_bundle(&bundle) {
            Ok(v) => {
                println!(
                    "{{\"valid\":true,\"oci_version\":{},\"rootfs\":{}}}",
                    serde_json::to_string(&v.config.oci_version).unwrap(),
                    serde_json::to_string(&v.rootfs_path.display().to_string()).unwrap()
                );
            }
            Err(e) => {
                eprintln!("ERROR: {}", e);
                process::exit(1);
            }
        },
        Commands::Run { file } => match load_from_file(&file) {
            Ok(ciu) => {
                use ciu_spec::schema::ExecutionType;
                use execution::{
                    ExecutionInstance, ExecutionPolicy, PlatformBackend, ResourceBudget,
                    SpawnRequest, WorkloadSpec,
                };

                let id = compute_identity(&ciu).expect("identity");
                println!("[nexus-exec] Identity: {}", id);

                if ciu.execution.r#type != ExecutionType::Native {
                    eprintln!(
                        "ERROR: unsupported execution type {:?} (fail-closed; only Native is wired)",
                        ciu.execution.r#type
                    );
                    process::exit(3);
                }

                let Some(backend) = execution::backends::default_backend() else {
                    eprintln!("ERROR: no execution backend available on this platform");
                    process::exit(3);
                };

                let req = SpawnRequest {
                    id: id.clone(),
                    workload: WorkloadSpec::Native {
                        executable: ciu.execution.executable.clone(),
                        args: ciu.execution.args.clone(),
                        pid_namespace: false,
                        net_namespace: false,
                        no_new_privs: false,
                    },
                    budget: ResourceBudget {
                        memory_max_bytes: ciu.resources.memory.limit,
                        pids_max: ciu.resources.pids.limit,
                        ..Default::default()
                    },
                    policy: ExecutionPolicy::default(),
                };

                match backend.spawn(req) {
                    Ok(mut inst) => match inst.wait() {
                        Ok(status) => {
                            println!(
                                "[nexus-exec] exit code={:?} signal={:?} elapsed_us={}",
                                status.code,
                                status.signal,
                                inst.accounting().elapsed_us
                            );
                            let _ = inst.destroy();
                            process::exit(status.code.unwrap_or(1));
                        }
                        Err(e) => {
                            eprintln!("ERROR: wait failed: {}", e);
                            process::exit(1);
                        }
                    },
                    Err(e) => {
                        eprintln!("ERROR: spawn failed (fail-closed): {}", e);
                        process::exit(1);
                    }
                }
            }
            Err(e) => {
                eprintln!("ERROR: {}", e);
                process::exit(1);
            }
        },
    }
}
