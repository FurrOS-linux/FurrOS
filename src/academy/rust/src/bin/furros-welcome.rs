use furros_academy::{
    tour::Tour,
    view::{self, Callbacks},
};
extern "C" {
    fn tour_welcome(callbacks: Callbacks) -> i32;
}
fn main() {
    furros_academy::show_version!();
    let args: Vec<_> = std::env::args().skip(1).collect();
    match Tour::from_args(&args) {
        Ok(model) => std::process::exit(view::run(model, tour_welcome)),
        Err(e) => {
            eprintln!("furros-welcome: {e}");
            std::process::exit(2)
        }
    }
}
