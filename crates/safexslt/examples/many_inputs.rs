//! One stylesheet, compiled once, on many inputs at the same time: `cargo run --example many_inputs`.

use safexslt::{Compiler, Failure};

const STYLE: &[u8] = br#"
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="text"/>
  <xsl:template match="/order">
    <xsl:value-of select="concat(@id, ': ', sum(item/@price))"/>
  </xsl:template>
</xsl:stylesheet>"#;

fn main() -> Result<(), Failure> {
    let style = Compiler::new().compile(STYLE)?;
    let orders: Vec<String> = (1..=8)
        .map(|n| format!(r#"<order id="{n}"><item price="{n}"/><item price="10"/></order>"#))
        .collect();
    let results: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = orders
            .iter()
            .map(|order| scope.spawn(|| style.run().transform(order.as_bytes())))
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().expect("a transform doesn't panic"))
            .collect()
    });
    for result in results {
        println!("{}", String::from_utf8_lossy(result?.bytes()));
    }
    Ok(())
}
