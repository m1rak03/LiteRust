// Render the exact native-style typed fixture, without launching an application or printer.
use literust_browser::{
    office_document::OfficeDocument,
    office_print::{preview, PrintLayout},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let layout: PrintLayout =
        serde_json::from_str(&std::env::args().nth(1).ok_or("Missing layout")?)?;
    let document =
        OfficeDocument::from_json(include_bytes!("../tools/office-native-layout.fixture.json"))?;
    print!("{}", preview(&document, layout)?);
    Ok(())
}
