use furros_academy::{
    school::{web_reader, School},
    view::{self, Callbacks},
};
use std::process::Command;

extern "C" {
    fn school_reader(callbacks: Callbacks) -> i32;
}

fn start() -> std::io::Result<i32> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--browser") {
        return Ok(School::from_args(&args)?.browser());
    }
    if !args.iter().any(|a| a == "--native") {
        if let Some(program) = web_reader() {
            // The helper has its own WebEngine dependencies. Loading a missing
            // plugin or losing the renderer must not take down the Qt reader.
            match Command::new(program).args(&args).status() {
                Ok(status) if status.success() => return Ok(0),
                Ok(status) if status.code() == Some(130) => return Ok(130),
                Ok(status)
                    if args.iter().any(|a| a == "--screenshot") && status.code() == Some(1) =>
                {
                    return Ok(1)
                }
                _ => eprintln!("furros-academy: opening the Qt reader"),
            }
        }
    }
    Ok(view::run(School::from_args(&args)?, school_reader))
}

fn main() {
    furros_academy::show_version!();
    std::process::exit(start().unwrap_or_else(|e| {
        eprintln!("furros-academy: {e}");
        1
    }));
}
