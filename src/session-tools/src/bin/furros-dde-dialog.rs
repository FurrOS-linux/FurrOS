//! Optional graphical part of the DDE recovery prompt.
fn choose(text: &[String; 5]) -> i32 {
    use std::ffi::{c_char, CString};
    extern "C" {
        fn furros_dde_dialog(labels: *const *const c_char) -> i32;
    }
    let data = text
        .each_ref()
        .map(|s| CString::new(s.as_bytes()).expect("static labels"));
    let labels = data.each_ref().map(|s| s.as_ptr());
    // SAFETY: The dialog reads exactly five strings synchronously, while data lives.
    unsafe { furros_dde_dialog(labels.as_ptr()) }
}

fn main() {
    furros_session_tools::show_version!();
    let action = match choose(&furros_session_tools::dde_labels()) {
        1 => "update",
        2 => "logout",
        _ => "closed",
    };
    println!("{action}");
}
