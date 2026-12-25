//! A run that never touches the disk: files come from a map, extra documents go into one.
//! `cargo run --example in_memory`.

use std::collections::HashMap;

use safexslt::{Compiler, Documents, Failure};

const STYLE: &[u8] = br#"
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" extension-element-prefixes="exsl">
  <xsl:template match="/book">
    <contents><xsl:apply-templates select="chapter"/></contents>
  </xsl:template>
  <xsl:template match="chapter">
    <link to="{@id}.html"/>
    <exsl:document href="{@id}.html" method="html">
      <h1><xsl:value-of select="document('titles.xml')//title[@for = current()/@id]"/></h1>
    </exsl:document>
  </xsl:template>
</xsl:stylesheet>"#;

fn main() -> Result<(), Failure> {
    let files = HashMap::from([(
        "titles.xml",
        r#"<titles><title for="a">First</title><title for="b">Second</title></titles>"#,
    )]);
    let output = Compiler::new()
        .loader(move |address| files.get(address).map(|text| text.as_bytes().to_vec()))
        .compile(STYLE)?
        .run()
        .documents(Documents::Collect)
        .transform(br#"<book><chapter id="a"/><chapter id="b"/></book>"#)?;
    println!("{}", String::from_utf8_lossy(output.bytes()));
    for document in output.documents() {
        println!("--- {}", document.name());
        println!("{}", String::from_utf8_lossy(document.bytes()));
    }
    Ok(())
}
