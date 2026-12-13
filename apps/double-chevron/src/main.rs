use std::process::ExitCode;

use dc_core::RendererKind;
use double_chevron::{parse_args, run_cpu_shot, run_gpu_shot, Mode, USAGE};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Err(msg) if msg == USAGE => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(2)
        }
        Ok(Mode::CpuShot { path, screen }) => match run_cpu_shot(&path, screen) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("[double-chevron] {e}");
                ExitCode::FAILURE
            }
        },
        Ok(Mode::GpuShot { path, screen }) => match run_gpu_shot(&path, screen) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("[double-chevron] {e}");
                ExitCode::FAILURE
            }
        },
        Ok(Mode::Gui(options)) => {
            match options.forced {
                Some(RendererKind::Cpu) => {
                    println!("[double-chevron] CPU renderer requested (--cpu)")
                }
                Some(RendererKind::Gpu) => {
                    println!("[double-chevron] GPU renderer requested (--gpu)")
                }
                None => println!("[double-chevron] renderer auto-select: GPU, CPU fallback"),
            }
            println!(
                "[double-chevron] {} | fps cap: {}",
                if options.windowed {
                    "windowed 960x640"
                } else {
                    "fullscreen at screen resolution"
                },
                match options.fps_cap {
                    Some(0) => "uncapped".to_string(),
                    Some(hz) => format!("{hz} Hz"),
                    None => "display refresh rate".to_string(),
                }
            );
            double_chevron::app::run(options);
            ExitCode::SUCCESS
        }
    }
}
