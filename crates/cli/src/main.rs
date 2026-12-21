mod dev_tools;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use ferrous_cms_core::backup::{create_backup, restore_backup};
use ferrous_cms_core::config::Config;
use ferrous_cms_core::models::{validate_password, SiteProfile, CMS_VERSION};
use ferrous_cms_core::repo::{CreateUserParams, InitialInstallParams};
use ferrous_cms_core::security::hash_password;
use ferrous_cms_core::AppContext;
use ferrous_cms_web::build_app_router;
use std::io::Read as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "ferrous-cms",
    version = CMS_VERSION,
    about = "FerrousCMS — Pure-Rust self-hosted CMS (standalone or integrated with Ferrous Panel)"
)]
struct Cli {
    /// Path to optional TOML config file (overrides defaults; env vars still take precedence).
    #[arg(long, global = true, env = "FERROUS_CMS_CONFIG")]
    config: Option<PathBuf>,

    /// Override DATABASE_URL (sqlite://... or postgres://...).
    #[arg(long, global = true)]
    database_url: Option<String>,

    /// Override site data directory.
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the HTTP server (Public SSR + Embedded Admin UI + REST API + Scheduled Publisher).
    Serve {
        /// Override bind address (e.g. 127.0.0.1:8080).
        #[arg(long)]
        bind: Option<String>,
    },
    /// Run SQLx database migrations for the configured database driver.
    Migrate,
    /// Non-interactive first-run installer (ideal for Ferrous Panel 1-Click & automation).
    Install {
        #[arg(long, default_value = "FerrousCMS")]
        site_title: String,
        #[arg(long, default_value = "")]
        site_tagline: String,
        #[arg(long)]
        public_url: Option<String>,
        #[arg(long, default_value = "vi")]
        default_locale: String,
        #[arg(long, default_value = "news")]
        profile: String,
        #[arg(long)]
        admin_user: String,
        #[arg(long)]
        admin_email: String,
        #[arg(long, default_value = "Administrator")]
        admin_display_name: String,
        /// Read admin password from STDIN (recommended — never leaks in shell history or `ps`).
        #[arg(long)]
        admin_pass_stdin: bool,
        /// Read admin password from the specified environment variable name.
        #[arg(long)]
        admin_pass_env: Option<String>,
    },
    /// Create a crash-consistent `.tar.zst` backup (DB + media + SHA-256 manifest).
    Backup {
        /// Optional custom destination path (defaults to `<data_dir>/backups/ferrous-cms-<ts>.tar.zst`).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Verify SHA-256 manifest and restore a `.tar.zst` backup archive.
    Restore {
        /// Path to the `.tar.zst` archive to restore.
        #[arg(long)]
        input: PathBuf,
    },
    /// Manage CMS users directly from CLI.
    User {
        #[command(subcommand)]
        action: UserCommand,
    },
    /// Probe a running FerrousCMS `/healthz` endpoint.
    Health {
        #[arg(long, default_value = "http://127.0.0.1:8080/healthz")]
        url: String,
    },
    /// Print version metadata (optionally JSON for Ferrous Panel).
    Version {
        #[arg(long)]
        json: bool,
    },
    /// Generate an Ed25519 publisher signing keypair (.key 0600 + .pub).
    Keygen {
        /// Directory where `<name>.key` and `<name>.pub` will be created.
        #[arg(long, default_value = ".")]
        out: PathBuf,
        /// File prefix for the generated keypair.
        #[arg(long, default_value = "ferrous-publisher")]
        name: String,
    },
    /// Theme developer tooling (new, validate, pack, sign, dev hot-reload).
    Theme {
        #[command(subcommand)]
        action: ThemeCommand,
    },
    /// WebAssembly plugin developer tooling (new, validate, pack, sign, dev hot-reload).
    Plugin {
        #[command(subcommand)]
        action: PluginCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ThemeCommand {
    /// Scaffold a new Extension Spec v1 theme directory.
    New {
        /// Target directory to create.
        dir: PathBuf,
        /// Canonical Spec v1 ID in `author.name` format (e.g. `studio.nordic`).
        #[arg(long)]
        id: String,
        /// Human-readable theme title.
        #[arg(long)]
        name: String,
        /// Optional custom URL slug (defaults to derived from --id).
        #[arg(long)]
        slug: Option<String>,
        /// Theme category (news, shop, company, portfolio, general).
        #[arg(long, default_value = "general")]
        category: String,
        /// Optional parent theme slug for child themes.
        #[arg(long, default_value = "")]
        parent: String,
        /// Author / studio name.
        #[arg(long, default_value = "FerrousCMS Author")]
        author: String,
    },
    /// Validate a theme directory or `.zip` archive (manifest, Spec v1, MiniJinja compile, signature).
    Validate {
        /// Path to theme directory or `.zip` file.
        target: PathBuf,
        /// Optional trusted Ed25519 public key (base64/hex or path to `.pub` file). Repeatable.
        #[arg(long = "trusted-key")]
        trusted_keys: Vec<String>,
    },
    /// Package a theme directory into a deterministic Spec v1 `.zip` (optionally Ed25519-signed).
    Pack {
        /// Path to theme directory.
        dir: PathBuf,
        /// Output `.zip` path (defaults to `<dir>/<slug>-<version>.zip`).
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        /// Path to Ed25519 private key file (`.key`) to sign the package.
        #[arg(long)]
        sign_key: Option<PathBuf>,
        /// Environment variable containing the Ed25519 private key (CI-friendly).
        #[arg(long)]
        sign_key_env: Option<String>,
    },
    /// Sign a theme directory or `.zip` archive with an Ed25519 key.
    Sign {
        /// Path to theme directory or `.zip` archive.
        target: PathBuf,
        /// Path to Ed25519 private key file (`.key`).
        #[arg(long)]
        key: Option<PathBuf>,
        /// Environment variable containing the Ed25519 private key.
        #[arg(long)]
        key_env: Option<String>,
        /// Optional output `.zip` path.
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Watch a theme directory, validate & hot-reload into `<data_dir>/themes/<slug>`, and run dev server.
    Dev {
        /// Path to theme source directory.
        dir: PathBuf,
        /// Override HTTP bind address (defaults to config bind_addr, e.g. 127.0.0.1:8080).
        #[arg(long)]
        bind: Option<String>,
        /// Watch and sync theme files without starting an embedded HTTP server.
        #[arg(long)]
        no_server: bool,
    },
}

#[derive(Debug, Subcommand)]
enum PluginCommand {
    /// Scaffold a new Rust `wasm32-unknown-unknown` Extension Spec v1 / ABI v1 plugin project.
    New {
        /// Target directory to create.
        dir: PathBuf,
        /// Canonical Spec v1 ID in `author.name` format (e.g. `acme.vietship`).
        #[arg(long)]
        id: String,
        /// Human-readable plugin name.
        #[arg(long)]
        name: String,
        /// Optional custom URL slug (defaults to derived from --id).
        #[arg(long)]
        slug: Option<String>,
        /// Starter template (`basic`, `shipping`, or `widget`).
        #[arg(long, default_value = "basic")]
        template: String,
        /// Author / studio name.
        #[arg(long, default_value = "FerrousCMS Author")]
        author: String,
        /// Optional local path to `crates/plugin-sdk` instead of GitHub git dependency.
        #[arg(long)]
        sdk_path: Option<PathBuf>,
    },
    /// Validate a plugin directory or `.zip` archive (manifest, ABI v1, Wasmtime bytecode, signature).
    Validate {
        /// Path to plugin directory or `.zip` file.
        target: PathBuf,
        /// Optional trusted Ed25519 public key (base64/hex or path to `.pub` file). Repeatable.
        #[arg(long = "trusted-key")]
        trusted_keys: Vec<String>,
    },
    /// Package a plugin directory into a deterministic Spec v1 `.zip` (optionally compiling WASM & signing).
    Pack {
        /// Path to plugin directory.
        dir: PathBuf,
        /// Output `.zip` path (defaults to `<dir>/<slug>-<version>.zip`).
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        /// Run `cargo build --release --target wasm32-unknown-unknown` before packing.
        #[arg(long)]
        build: bool,
        /// Path to Ed25519 private key file (`.key`) to sign the package.
        #[arg(long)]
        sign_key: Option<PathBuf>,
        /// Environment variable containing the Ed25519 private key (CI-friendly).
        #[arg(long)]
        sign_key_env: Option<String>,
    },
    /// Sign a plugin directory or `.zip` archive with an Ed25519 key.
    Sign {
        /// Path to plugin directory or `.zip` archive.
        target: PathBuf,
        /// Path to Ed25519 private key file (`.key`).
        #[arg(long)]
        key: Option<PathBuf>,
        /// Environment variable containing the Ed25519 private key.
        #[arg(long)]
        key_env: Option<String>,
        /// Optional output `.zip` path.
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Watch a Rust plugin directory, rebuild `wasm32-unknown-unknown`, hot-reload, and run dev server.
    Dev {
        /// Path to plugin project directory.
        dir: PathBuf,
        /// Override HTTP bind address (defaults to config bind_addr, e.g. 127.0.0.1:8080).
        #[arg(long)]
        bind: Option<String>,
        /// Watch and rebuild/sync plugin without starting an embedded HTTP server.
        #[arg(long)]
        no_server: bool,
    },
}

#[derive(Debug, Subcommand)]
enum UserCommand {
    /// List all users in the configured database.
    List,
    /// Create a user non-interactively (password via --pass-stdin or --pass-env).
    Create {
        #[arg(long)]
        username: String,
        #[arg(long)]
        email: String,
        #[arg(long)]
        display_name: String,
        #[arg(long, default_value = "editor")]
        role: String,
        #[arg(long)]
        pass_stdin: bool,
        #[arg(long)]
        pass_env: Option<String>,
    },
    /// Reset a user's password and revoke all active sessions.
    ResetPassword {
        #[arg(long)]
        username: String,
        #[arg(long)]
        pass_stdin: bool,
        #[arg(long)]
        pass_env: Option<String>,
    },
}

fn read_secret_password(use_stdin: bool, env_var: Option<&str>) -> Result<String> {
    if let Some(var_name) = env_var {
        let val = std::env::var(var_name)
            .with_context(|| format!("environment variable '{var_name}' is not set"))?;
        let trimmed = val.trim_end_matches(['\r', '\n']).to_string();
        validate_password(&trimmed)?;
        return Ok(trimmed);
    }
    if use_stdin {
        let mut buf = String::new();
        std::io::stdin()
            .take(4096)
            .read_to_string(&mut buf)
            .context("failed to read password from stdin")?;
        let trimmed = buf.trim_end_matches(['\r', '\n']).to_string();
        validate_password(&trimmed)?;
        return Ok(trimmed);
    }
    bail!("password must be supplied securely via --admin-pass-stdin / --pass-stdin or --admin-pass-env / --pass-env")
}

fn load_effective_config(cli: &Cli, bind_override: Option<&str>) -> Result<Config> {
    let cfg = Config::load_with_overrides(
        cli.config.as_deref(),
        cli.database_url.as_deref(),
        cli.data_dir.as_deref(),
        bind_override,
    )?;
    Ok(cfg)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("ferrous_cms=info,tower_http=info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();

    match cli.command {
        Command::Version { json } => {
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "service": "ferrous-cms",
                        "version": CMS_VERSION,
                        "license": "MIT OR Apache-2.0"
                    })
                );
            } else {
                println!("ferrous-cms {CMS_VERSION}");
            }
            Ok(())
        }
        Command::Health { url } => {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()?;
            let resp = client.get(&url).send().await?;
            let status = resp.status();
            let body = resp.text().await?;
            println!("{body}");
            if !status.is_success() {
                bail!("health endpoint returned HTTP {status}");
            }
            Ok(())
        }
        Command::Migrate => {
            let cfg = load_effective_config(&cli, None)?;
            let ctx = AppContext::init(cfg).await?;
            println!("Migrations up to date (driver={})", ctx.db.driver_name());
            Ok(())
        }
        Command::Backup { ref output } => {
            let cfg = load_effective_config(&cli, None)?;
            let ctx = AppContext::init(cfg).await?;
            let summary = create_backup(&ctx, output.clone()).await?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
        Command::Restore { ref input } => {
            let cfg = load_effective_config(&cli, None)?;
            let ctx = AppContext::init(cfg).await?;
            let manifest = restore_backup(&ctx, input.clone()).await?;
            println!("{}", serde_json::to_string_pretty(&manifest)?);
            Ok(())
        }
        Command::Install {
            ref site_title,
            ref site_tagline,
            ref public_url,
            ref default_locale,
            ref profile,
            ref admin_user,
            ref admin_email,
            ref admin_display_name,
            admin_pass_stdin,
            ref admin_pass_env,
        } => {
            let cfg = load_effective_config(&cli, None)?;
            let ctx = AppContext::init(cfg).await?;
            let password = read_secret_password(admin_pass_stdin, admin_pass_env.as_deref())?;
            let parsed_profile = SiteProfile::parse(profile)?;
            let password_hash = hash_password(password).await?;
            let effective_url = public_url
                .clone()
                .unwrap_or_else(|| ctx.config.public_url.clone());

            let (user, settings) = ctx
                .db
                .complete_initial_setup(InitialInstallParams {
                    site_title: site_title.clone(),
                    site_tagline: site_tagline.clone(),
                    public_url: effective_url,
                    default_locale: default_locale.clone(),
                    profile: parsed_profile,
                    admin_username: admin_user.clone(),
                    admin_email: admin_email.clone(),
                    admin_display_name: admin_display_name.clone(),
                    admin_password_hash: password_hash,
                    ip_addr: "cli".to_string(),
                })
                .await?;
            println!(
                "{}",
                serde_json::json!({
                    "installed": true,
                    "adminUser": user.username,
                    "adminEmail": user.email,
                    "siteTitle": settings.site_title,
                    "activeModules": settings.active_modules,
                    "activeTheme": settings.active_theme,
                    "dbDriver": ctx.db.driver_name()
                })
            );
            Ok(())
        }
        Command::User { ref action } => {
            let cfg = load_effective_config(&cli, None)?;
            let ctx = AppContext::init(cfg).await?;
            match action {
                UserCommand::List => {
                    let users = ctx.db.list_users().await?;
                    println!("{}", serde_json::to_string_pretty(&users)?);
                    Ok(())
                }
                UserCommand::Create {
                    username,
                    email,
                    display_name,
                    role,
                    pass_stdin,
                    pass_env,
                } => {
                    let pw = read_secret_password(*pass_stdin, pass_env.as_deref())?;
                    let hash = hash_password(pw).await?;
                    let created = ctx
                        .db
                        .create_user(CreateUserParams {
                            username: username.clone(),
                            email: email.clone(),
                            display_name: display_name.clone(),
                            password_hash: hash,
                            bio: String::new(),
                            locale: "vi".to_string(),
                            is_active: true,
                            role_slugs: vec![role.clone()],
                        })
                        .await?;
                    println!("{}", serde_json::to_string_pretty(&created)?);
                    Ok(())
                }
                UserCommand::ResetPassword {
                    username,
                    pass_stdin,
                    pass_env,
                } => {
                    let pw = read_secret_password(*pass_stdin, pass_env.as_deref())?;
                    let user = ctx
                        .db
                        .find_user_by_identifier(username)
                        .await?
                        .with_context(|| format!("user '{username}' not found"))?;
                    let hash = hash_password(pw).await?;
                    ctx.db.update_user_password(&user.id, &hash, true).await?;
                    println!(
                        "Password reset and sessions revoked for '{}'",
                        user.username
                    );
                    Ok(())
                }
            }
        }
        Command::Serve { ref bind } => {
            let cfg = load_effective_config(&cli, bind.as_deref())?;
            let addr = cfg.bind_addr;
            let ctx = AppContext::init(cfg).await?;
            let scheduler = ctx.spawn_background_scheduler();
            let app = build_app_router(ctx.clone());
            let listener = TcpListener::bind(addr)
                .await
                .with_context(|| format!("failed to bind FerrousCMS on {addr}"))?;
            tracing::info!(
                bind = %addr,
                db_driver = ctx.db.driver_name(),
                version = CMS_VERSION,
                "FerrousCMS server listening"
            );
            let res = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown_signal())
            .await
            .context("HTTP server exited with error");
            scheduler.abort();
            res?;
            Ok(())
        }
        Command::Keygen { ref out, ref name } => dev_tools::cmd_keygen(out, name),
        Command::Theme { ref action } => {
            let data_dir = cli
                .data_dir
                .clone()
                .unwrap_or_else(|| PathBuf::from("./data"));
            match action {
                ThemeCommand::New {
                    dir,
                    id,
                    name,
                    slug,
                    category,
                    parent,
                    author,
                } => dev_tools::cmd_theme_new(
                    dir,
                    id,
                    name,
                    slug.as_deref(),
                    category,
                    parent,
                    author,
                ),
                ThemeCommand::Validate {
                    target,
                    trusted_keys,
                } => dev_tools::cmd_theme_validate(target, &data_dir, trusted_keys),
                ThemeCommand::Pack {
                    dir,
                    out,
                    sign_key,
                    sign_key_env,
                } => dev_tools::cmd_theme_pack(
                    dir,
                    out.as_deref(),
                    sign_key.as_deref(),
                    sign_key_env.as_deref(),
                    &data_dir,
                ),
                ThemeCommand::Sign {
                    target,
                    key,
                    key_env,
                    out,
                } => dev_tools::cmd_theme_sign(
                    target,
                    key.as_deref(),
                    key_env.as_deref(),
                    out.as_deref(),
                    &data_dir,
                ),
                ThemeCommand::Dev {
                    dir,
                    bind,
                    no_server,
                } => {
                    let cfg = load_effective_config(&cli, bind.as_deref())?;
                    dev_tools::cmd_theme_dev(dir, cfg, *no_server, shutdown_signal()).await
                }
            }
        }
        Command::Plugin { ref action } => match action {
            PluginCommand::New {
                dir,
                id,
                name,
                slug,
                template,
                author,
                sdk_path,
            } => dev_tools::cmd_plugin_new(
                dir,
                id,
                name,
                slug.as_deref(),
                template,
                author,
                sdk_path.as_deref(),
            ),
            PluginCommand::Validate {
                target,
                trusted_keys,
            } => dev_tools::cmd_plugin_validate(target, trusted_keys),
            PluginCommand::Pack {
                dir,
                out,
                build,
                sign_key,
                sign_key_env,
            } => dev_tools::cmd_plugin_pack(
                dir,
                out.as_deref(),
                *build,
                sign_key.as_deref(),
                sign_key_env.as_deref(),
            ),
            PluginCommand::Sign {
                target,
                key,
                key_env,
                out,
            } => dev_tools::cmd_plugin_sign(
                target,
                key.as_deref(),
                key_env.as_deref(),
                out.as_deref(),
            ),
            PluginCommand::Dev {
                dir,
                bind,
                no_server,
            } => {
                let cfg = load_effective_config(&cli, bind.as_deref())?;
                dev_tools::cmd_plugin_dev(dir, cfg, *no_server, shutdown_signal()).await
            }
        },
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            let _ = sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutdown signal received, draining connections");
}
