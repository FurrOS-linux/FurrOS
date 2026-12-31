#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = furros_migration::channel47::run(&std::env::args().skip(1).collect::<Vec<_>>())
    {
        eprintln!("Переход на 4.7 остановлен. {e}");
        std::process::exit(1);
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Переход на 4.7 доступен в FurrOS Arch x86_64.");
    std::process::exit(1);
}
