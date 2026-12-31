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
    Inspect {
        file: PathBuf,
        /// Emit machine-readable JSON instead of pretty text
        #[arg(long)]
        json: bool,
    },
    /// Compute the content-addressed identity of a CIU
    Hash { file: PathBuf },
    /// Run a CIU (Phase 1 skeleton — not yet fully implemented)
    Run { file: PathBuf },
    /// Print the current platform backend's capabilities as JSON
    Capabilities,
    /// Validate an OCI bundle directory (config.json + rootfs); execution not included
    OciValidate { bundle: PathBuf },
    /// Validate then spawn the bundle process via the platform backend.
    /// NOTE: rootfs mounting/cwd are not applied yet (no fs isolation) —
    /// the executable is resolved on the host, honestly reported.
    OciRun { bundle: PathBuf },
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
        Commands::Inspect { file, json } => match load_from_file(&file) {
            Ok(ciu) => match compute_identity(&ciu) {
                Ok(id) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::json!({
                                "identity": id,
                                "name": ciu.identity.name,
                                "executable": ciu.execution.executable,
                                "type": format!("{:?}", ciu.execution.r#type),
                                "rootfs_type": format!("{:?}", ciu.filesystem.root.r#type),
                                "rootfs_content_id": ciu.filesystem.root.content_id,
                            })
                        );
                        return;
                    }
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
        Commands::OciRun { bundle } => match oci::validate_bundle(&bundle) {
            Ok(v) => {
                use execution::{
                    ExecutionInstance, ExecutionPolicy, PlatformBackend, ResourceBudget,
                    SpawnRequest, WorkloadSpec,
                };
                let Some(process) = &v.config.process else {
                    eprintln!("ERROR: bundle has no process (fail-closed)");
                    process::exit(3);
                };
                if process.args.is_empty() {
                    eprintln!("ERROR: bundle process.args empty (fail-closed)");
                    process::exit(3);
                }
                let (pid_namespace, net_namespace) = match oci::namespace_flags(&v.config) {
                    Ok(f) => f,
                    Err(e) => {
                        eprintln!("ERROR: {e} (fail-closed)");
                        process::exit(3);
                    }
                };
                let Some(backend) = execution::backends::default_backend() else {
                    eprintln!("ERROR: no execution backend available on this platform");
                    process::exit(3);
                };
                let (mem, pids) = v
                    .config
                    .linux
                    .as_ref()
                    .and_then(|l| l.resources.as_ref())
                    .map(|r| {
                        (
                            r.memory.as_ref().and_then(|m| m.limit),
                            r.pids.as_ref().and_then(|p| p.limit),
                        )
                    })
                    .unwrap_or((None, None));
                let req = SpawnRequest {
                    id: format!("oci-{}", bundle.display()),
                    workload: WorkloadSpec::Native {
                        executable: process.args[0].clone(),
                        args: process.args[1..].to_vec(),
                        pid_namespace,
                        net_namespace,
                        no_new_privs: false,
                        // cwd validated inside rootfs by oci::validate_bundle.
                        cwd: v.cwd.clone(),
                        env: process.env.clone(),
                    },
                    budget: ResourceBudget {
                        memory_max_bytes: mem,
                        pids_max: pids,
                        ..Default::default()
                    },
                    policy: ExecutionPolicy::default(),
                };
                println!(
                    "[nexus-exec] oci rootfs={} cwd={:?} (mount not applied; host executable resolution, cwd applied)",
                    v.rootfs_path.display(),
                    v.cwd
                );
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
                        cwd: None,
                        env: ciu
                            .execution
                            .env
                            .iter()
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect(),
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
