//! A small xsltproc: `cargo run --example transform -- style.xsl input.xml [name=value ...]`.

use std::io::Write;
use std::process::ExitCode;

use safexslt::{Compiler, Failure};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [stylesheet, input, params @ ..] = args.as_slice() else {
        eprintln!("usage: transform STYLESHEET INPUT [NAME=VALUE ...]");
        return ExitCode::from(2);
    };
    match transform(stylesheet, input, params) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("{failure}");
            ExitCode::FAILURE
        }
    }
}

fn transform(stylesheet: &str, input: &str, params: &[String]) -> Result<(), Failure> {
    let style = Compiler::new().compile_file(stylesheet)?;
    eprint!("{}", style.warnings());
    let mut run = style.run();
    for param in params {
        let (name, value) = param.split_once('=').unwrap_or((param, ""));
        run = run.string_param(name, value);
    }
    let output = run.transform_file(input)?;
    eprint!("{}", output.messages());
    // Nothing useful can be done when the reader of the output is gone.
    let _ = std::io::stdout().write_all(output.bytes());
    Ok(())
}
