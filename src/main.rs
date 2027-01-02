//! Superpaper command line interface.
//!
//! Running `superpaper` without arguments opens the graphical application.
//! All arguments from the classic CLI (`--setimages`, `--profile`,
//! `--advanced`, `--perspective`, `--spangroups`, `--offsets`, `--command`,
//! `--debug`) are supported.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use superpaper::engine::{self, ApplyOptions, Engine};
use superpaper::profile;
use superpaper::profile::Profile;

#[derive(Parser, Debug)]
#[command(
    name = "superpaper",
    version,
    about = "Advanced multi-monitor wallpaper manager with PPI, bezel and perspective corrections",
    long_about = "Superpaper sets wallpapers across multiple monitors with pixel density, bezel and \
perspective corrections, per-display images, slideshows and profiles.\n\n\
Run without arguments to open the graphical application."
)]
struct Cli {
    /// Image(s) to set as wallpaper, starting from the left-most display.
    /// A single image is spanned across all displays.
    #[arg(short = 's', long = "setimages", num_args = 1.., value_name = "IMAGE")]
    setimages: Vec<String>,

    /// Span using the advanced settings (PPI, bezel, offsets, perspective).
    #[arg(short = 'a', long)]
    advanced: bool,

    /// Perspective preset to use with advanced spanning (e.g. "default").
    #[arg(long, value_name = "NAME")]
    perspective: Option<String>,

    /// Span groups: each argument lists the display indices of one group,
    /// e.g. --spangroups 0 12 35
    #[arg(long, num_args = 1.., value_name = "GROUP")]
    spangroups: Vec<String>,

    /// Manual offsets in pixels: an x y pair for every display.
    #[arg(short = 'o', long, num_args = 1.., allow_hyphen_values = true, value_name = "PX")]
    offsets: Vec<i64>,

    /// Apply a saved profile once and exit.
    #[arg(short = 'p', long, value_name = "NAME")]
    profile: Option<String>,

    /// Custom command used to set the wallpaper. Use {image} as a
    /// placeholder for the composed image path, e.g.:
    /// -c 'gsettings set org.gnome.desktop.background picture-uri file://{image}'
    #[arg(short = 'c', long, value_name = "COMMAND")]
    command: Option<String>,

    /// Enable debug logging.
    #[arg(short = 'd', long)]
    debug: bool,

    /// Launch the graphical application (default when no action is given).
    #[arg(long)]
    gui: bool,

    /// Render the composed wallpaper to PATH without applying it.
    #[arg(long, value_name = "PATH")]
    render: Option<PathBuf>,

    /// List detected monitors and exit.
    #[arg(long)]
    list_monitors: bool,

    /// List available profiles and exit.
    #[arg(long)]
    list_profiles: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let mut engine = Engine::load();
    let log_file = if engine.settings.logging {
        Some(engine.paths.log_path())
    } else {
        None
    };
    superpaper::logging::init(cli.debug, log_file.as_deref());
    for warning in &engine.warnings {
        eprintln!("warning: {warning}");
        log::warn!("启动提示: {warning}");
    }
    log::info!(
        "Superpaper {} 命令行启动 · 配置目录 {} · 缓存目录 {} · 显示器 {} 台",
        env!("CARGO_PKG_VERSION"),
        engine.paths.config_dir.display(),
        engine.paths.temp_dir.display(),
        engine.ds.num_displays()
    );

    if cli.list_monitors {
        print_monitors(&engine);
        return ExitCode::SUCCESS;
    }
    if cli.list_profiles {
        for name in engine.profiles() {
            println!("{name}");
        }
        return ExitCode::SUCCESS;
    }

    if let Some(cmd) = &cli.command {
        engine.settings.set_command = cmd.clone();
    }

    let has_set = !cli.setimages.is_empty();
    let has_profile = cli.profile.is_some();
    let render_only = cli.render.is_some();

    // Default action: GUI.
    if !has_set && !has_profile && !render_only {
        return run_gui(engine, cli.profile.clone());
    }
    if cli.gui && cli.profile.is_some() && !render_only {
        let name = cli.profile.clone().unwrap();
        return run_gui(engine, Some(name));
    }
    if has_set && has_profile {
        eprintln!("error: pass either --setimages or --profile, not both");
        return ExitCode::FAILURE;
    }
    if !has_set && !has_profile {
        eprintln!(
            "error: pass image(s) with -s/--setimages, a profile with -p/--profile, or --render"
        );
        return ExitCode::FAILURE;
    }

    if has_set {
        for f in &cli.setimages {
            if !Path::new(f).is_file() {
                eprintln!("error: not a file: {f}");
                return ExitCode::FAILURE;
            }
        }
        let mut spangroups: Option<Vec<Vec<usize>>> = None;
        if !cli.spangroups.is_empty() {
            let mut groups = Vec::new();
            for token in &cli.spangroups {
                let mut ids = Vec::new();
                for ch in token.chars() {
                    match ch.to_digit(10) {
                        Some(d) => ids.push(d as usize),
                        None => {
                            eprintln!("error: span group '{token}' contains a non-digit character");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                ids.sort_unstable();
                ids.dedup();
                if ids.is_empty() {
                    eprintln!("error: empty span group");
                    return ExitCode::FAILURE;
                }
                groups.push(ids);
            }
            spangroups = Some(groups);
        }
        let offsets = if cli.offsets.is_empty() {
            None
        } else {
            if cli.offsets.len() % 2 != 0 {
                eprintln!(
                    "error: pass width and height offsets as pairs for every display (even number of values)"
                );
                return ExitCode::FAILURE;
            }
            Some(
                cli.offsets
                    .chunks(2)
                    .map(|c| (c[0], c[1]))
                    .collect::<Vec<_>>(),
            )
        };
        let profile = profile::cli_profile(
            &cli.setimages,
            cli.advanced,
            cli.perspective.clone(),
            spangroups,
            offsets,
        );
        apply_and_report(&engine, &profile, &cli, false)
    } else {
        let name = cli.profile.clone().unwrap();
        let path = engine.paths.profile_path(&name);
        if !path.is_file() {
            eprintln!("error: no profile named '{name}'");
            let valid = engine.profiles();
            if !valid.is_empty() {
                eprintln!("available profiles: {}", valid.join(", "));
            }
            return ExitCode::FAILURE;
        }
        let profile = match profile::load_profile(&path) {
            Ok(p) => p,
            Err(err) => {
                eprintln!("error: failed to read profile: {err}");
                return ExitCode::FAILURE;
            }
        };
        apply_and_report(&engine, &profile, &cli, true)
    }
}

fn run_gui(engine: Engine, profile: Option<String>) -> ExitCode {
    log::info!("启动图形界面（预设配置方案: {:?}）", profile);
    match superpaper::gui::run(Some(engine), profile) {
        Ok(()) => {
            log::info!("图形界面已正常退出");
            ExitCode::SUCCESS
        }
        Err(err) => {
            log::error!("图形界面启动失败: {err}");
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn apply_and_report(
    engine: &Engine,
    profile: &Profile,
    cli: &Cli,
    record_active: bool,
) -> ExitCode {
    let opts = ApplyOptions {
        render_only: cli.render.is_some(),
        keep_canvas: false,
        output_override: cli.render.clone(),
        progress: None,
    };
    match engine::apply_profile(engine, profile, &opts, None) {
        Ok(result) => {
            if let Some(_out) = &cli.render {
                println!("{}", result.output.display());
            } else {
                println!(
                    "Applied profile '{}' ({}) in {} ms: {}",
                    profile.name,
                    result.plan_summary,
                    result.elapsed_ms,
                    result.output.display()
                );
                log::info!(
                    "命令行应用成功: 方案「{}」 {}，用时 {} ms，输出 {}",
                    profile.name,
                    result.plan_summary,
                    result.elapsed_ms,
                    result.output.display()
                );
                if record_active {
                    profile::write_active_profile(&engine.paths, &profile.name);
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            log::error!("应用失败: {err}");
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn print_monitors(engine: &Engine) {
    let ds = &engine.ds;
    println!("Detected {} display(s):", ds.displays.len());
    for (i, d) in ds.displays.iter().enumerate() {
        let (diag_mm, diag_in) = d.diagonal_size();
        let phys = if d.phys_size_failed {
            format!(
                "{:.0}x{:.0} mm (assumed, detection failed)",
                d.phys_size_mm.0, d.phys_size_mm.1
            )
        } else {
            format!(
                "{:.0}x{:.0} mm ({diag_in}\" / {diag_mm:.0} mm)",
                d.phys_size_mm.0, d.phys_size_mm.1
            )
        };
        println!(
            "  [{i}] {name}\n      resolution: {rw}x{rh} at ({x}, {y})\n      physical:   {phys}\n      ppi:        {ppi:.1} (normalised resolution {nw:.0}x{nh:.0})\n      layout pos: ({lx:.0}, {ly:.0})  bezel: ({bw:.0}, {bh:.0}) px",
            name = d.name,
            rw = d.resolution.0,
            rh = d.resolution.1,
            x = d.digital_offset.0,
            y = d.digital_offset.1,
            ppi = d.ppi,
            nw = d.ppi_norm_resolution.0,
            nh = d.ppi_norm_resolution.1,
            lx = d.ppi_norm_offset.0,
            ly = d.ppi_norm_offset.1,
            bw = d.ppi_norm_bezels.0,
            bh = d.ppi_norm_bezels.1,
        );
    }
    let (cw, ch) = ds.desktop_canvas();
    println!("Desktop canvas: {cw}x{ch}");
    println!("Desktop environment: {}", engine.desktop().label());
}

#[allow(dead_code)]
fn unused(_: &Profile) -> Option<profile::SpanMode> {
    None
}
