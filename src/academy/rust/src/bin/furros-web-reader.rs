use furros_academy::{
    school::{use_reader, School},
    view::{self, Callbacks},
};
use std::path::Path;

extern "C" {
    fn school_web(callbacks: Callbacks) -> i32;
}

fn main() {
    furros_academy::show_version!();
    if unsafe { libc::geteuid() } == 0 || use_reader(Path::new("/")) {
        std::process::exit(2);
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    match School::from_args(&args) {
        Ok(model) => std::process::exit(view::run(model, school_web)),
        Err(e) => {
            eprintln!("furros-academy: {e}");
            std::process::exit(1);
        }
    }
}
