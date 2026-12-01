use std::io::{self, BufReader, BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = if let Some(path) = std::env::args_os().nth(1) {
        Box::new(std::fs::File::open(path)?) as Box<dyn io::Read>
    } else {
        Box::new(io::stdin().lock())
    };
    let scenario = serde_json::from_reader(BufReader::new(input))?;
    let stdout = io::stdout().lock();
    let mut output = BufWriter::new(stdout);
    serde_json::to_writer(&mut output, &tank_parity::run(scenario)?)?;
    writeln!(output)?;
    Ok(())
}
