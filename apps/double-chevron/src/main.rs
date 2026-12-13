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
        Ok(Mode::CpuShot(path)) => match run_cpu_shot(&path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("[double-chevron] {e}");
                ExitCode::FAILURE
            }
        },
        Ok(Mode::GpuShot(path)) => match run_gpu_shot(&path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("[double-chevron] {e}");
                ExitCode::FAILURE
            }
        },
        Ok(Mode::Gui { forced }) => {
            match forced {
                Some(RendererKind::Cpu) => {
                    println!("[double-chevron] CPU renderer requested (--cpu)")
                }
                Some(RendererKind::Gpu) => {
                    println!("[double-chevron] GPU renderer requested (--gpu)")
                }
                None => println!("[double-chevron] renderer auto-select: GPU, CPU fallback"),
            }
            double_chevron::app::run(forced);
            ExitCode::SUCCESS
        }
    }
}
