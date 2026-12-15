#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Never import an account without an explicit sign-in.
    cirroport::run(None)
}
