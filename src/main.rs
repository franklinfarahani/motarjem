#![windows_subsystem = "windows"]

mod studio;

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--licenses")) {
        println!("{}", include_str!("../LICENSE"));
        println!("{}", include_str!("../assets/OFL.txt"));
        println!("{}", include_str!("../assets/Inter-OFL.txt"));
        println!("{}", include_str!("../assets/Lucide-LICENSE.txt"));
        #[cfg(packaged_notices)]
        println!("{}", include_str!("../target/Rust-NOTICES.txt"));
        return;
    }
    studio::run();
}
