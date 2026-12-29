#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // the short-lived helper that talks to Steam; no window, no app
    if let [_, flag, action, id] = args.as_slice() {
        if flag == "--steam" {
            std::process::exit(freeframe::steam::helper(action, id));
        }
    }
    if args.get(1).is_some_and(|a| a == "--restore") {
        return freeframe::restore_everything();
    }
    freeframe::run()
}
