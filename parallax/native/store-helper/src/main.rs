//! `parallax-store-helper`: see lib.rs and docs/STORE.md section 8. Nothing is read from the
//! environment and no option exists: the arguments are a verb and package names.

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    std::process::exit(store_helper::main_with(&args, &store_helper::Env::default()));
}
