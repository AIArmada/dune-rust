#![forbid(unsafe_code)]

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    ExitCode::from(aiarmada_dune::run_cli(env::args().skip(1)))
}
