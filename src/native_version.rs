#[macro_export]
macro_rules! show_version {
    () => {
        if std::env::args_os().nth(1).is_some_and(|v| v == "--version") {
            println!(concat!(
                env!("CARGO_BIN_NAME"),
                " ",
                env!("CARGO_PKG_VERSION"),
                " source ",
                env!("FURROS_NATIVE_SOURCE")
            ));
            std::process::exit(0);
        }
    };
}
