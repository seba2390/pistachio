//! `pistachio-fileshare`: the file server for shared projects on a device of one's own (see
//! [`fileshare::cli`] for its commands).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(fileshare::cli::run(&args));
}
