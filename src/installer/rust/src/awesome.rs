pub(crate) fn awesome_config(stock: &str) -> String {
    let source = stock.replace("\r\n", "\n").replace('\r', "\n");
    let mut text = String::new();
    for line in source.split_inclusive('\n') {
        let start = line.trim_start_matches([' ', '\t']);
        let body = start.trim_end_matches([' ', '\t', '\n']);
        let replacement = if body.starts_with("beautiful.init(") && body.ends_with(')') {
            Some(r#"beautiful.init(os.getenv("HOME") .. "/.config/awesome/furros-theme.lua")"#)
        } else if body == r#"terminal = "xterm""# {
            Some(r#"terminal = "alacritty""#)
        } else {
            None
        };
        if let Some(replacement) = replacement {
            text.push_str(&line[..line.len() - start.len()]);
            text.push_str(replacement);
            if line.ends_with('\n') {
                text.push('\n');
            }
        } else {
            text.push_str(line);
        }
    }
    text.truncate(text.trim_end().len());
    text.push_str(
        r#"

awful.spawn.once("furros-firstrun")
awful.spawn.once("furros-picom")
awful.spawn.once("nm-applet")
awful.spawn.once("/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1")
awful.spawn.once("furros-wallpaper")
pcall(dofile, os.getenv("HOME") .. "/.config/awesome/furros-keys.lua")
"#,
    );
    text
}
