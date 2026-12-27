// Test-only fixture. Read bounded typed document JSON from stdin, render HTML.
// Never opens windows, sends print jobs, or fetches external resources.
use literust_browser::{
    office_document::OfficeDocument,
    office_print::{preview, PrintLayout},
};
use std::io::{self, Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let layout: PrintLayout =
        serde_json::from_str(&std::env::args().nth(1).ok_or("Missing layout")?)?;
    let mut input = Vec::new();
    io::stdin().take(512 * 1024 + 1).read_to_end(&mut input)?;
    let document = OfficeDocument::from_json(&input)?;
    print!("{}", preview(&document, layout)?);
    Ok(())
}
