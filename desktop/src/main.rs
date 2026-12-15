#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Only restore accounts explicitly remembered by this desktop profile.
    cirroport::run(None)
}
