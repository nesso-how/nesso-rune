//! The program as a command in a terminal. What it does is in the host.

use crate::{plugins, trial};
use nesso_host::{cli, storage::data_folder};
use nesso_ui::{FAMILIES, FONTS};
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

/// What was typed after `nesso`, unless it opens the window: without anything, or with the options
/// of Rune, such as `--scene`.
pub fn args() -> Option<Vec<String>> {
    let args = env::args_os().skip(1);
    let args: Vec<_> = args.map(|arg| arg.to_string_lossy().into()).collect();
    let first: &String = args.first()?;
    let ours = !first.starts_with('-')
        || ["--as", "--help", "-h"]
            .iter()
            .any(|own| first.starts_with(own));
    ours.then_some(args)
}

pub fn run(args: Vec<String>) -> ExitCode {
    // For `nesso.measure`: without a window nobody loads them.
    let _fonts = rune::text::with_fonts(FONTS, FAMILIES);
    let plugins = plugins::none(Default::default(), Default::default());
    // If nobody is reading any more, there is nobody to tell.
    let answer = cli::run(
        args,
        io::stdin(),
        data_folder,
        plugins,
        plugins::bundled(),
        plugins::theme_files(),
        trial::run,
    );
    match answer {
        Ok(answer) => {
            writeln!(io::stdout(), "{answer}").ok();
            ExitCode::SUCCESS
        }
        Err(error) => {
            writeln!(io::stderr(), "{error}").ok();
            ExitCode::FAILURE
        }
    }
}
