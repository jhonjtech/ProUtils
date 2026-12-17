use crate::b64::{self, Variant};
use crate::codec::{self, Charset};
use crate::json_fmt::{self, Indent};
use crate::xml2json;
use crate::xml_fmt::{self, XmlIndent};
use crate::xslt;

#[test]
fn json_pretty_keeps_order_and_precision() {
    let out = json_fmt::format(r#"{"z":1,"a":12345678901234567890.123456789,"m":[true,null,"ñ"]}"#, Indent::Spaces(2)).unwrap();
    let z = out.find("\"z\"").unwrap();
    let a = out.find("\"a\"").unwrap();
    assert!(z < a, "orden de claves");
    assert!(out.contains("12345678901234567890.123456789"), "precisión: {out}");
    assert!(out.contains("\n  \"z\": 1"));
    assert_eq!(json_fmt::format(&out, Indent::Minified).unwrap(), r#"{"z":1,"a":12345678901234567890.123456789,"m":[true,null,"ñ"]}"#);
}

#[test]
fn json_error_has_position() {
    let e = json_fmt::format("{\"a\": }", Indent::Tab).unwrap_err();
    assert!(e.contains("línea 1"), "{e}");
}

#[test]
fn xml_pretty_basic_and_mixed() {
    let src = "<?xml version=\"1.0\"?><r a='1'><x>  hola </x><e/><p>uno <b>dos</b> tres</p><!-- c --><y><z/></y></r>";
    let out = xml_fmt::format(src, XmlIndent::Spaces(2)).unwrap();
    let expected = "<?xml version=\"1.0\"?>\n<r a='1'>\n  <x>hola</x>\n  <e/>\n  <p>uno <b>dos</b> tres</p>\n  <!-- c -->\n  <y>\n    <z/>\n  </y>\n</r>";
    assert_eq!(out, expected);
    // idempotente
    assert_eq!(xml_fmt::format(&out, XmlIndent::Spaces(2)).unwrap(), expected);
    let min = xml_fmt::format(&out, XmlIndent::Minified).unwrap();
    assert_eq!(min, "<?xml version=\"1.0\"?><r a='1'><x>hola</x><e/><p>uno <b>dos</b> tres</p><!-- c --><y><z/></y></r>");
}

#[test]
fn xml_cdata_entities_and_errors() {
    let out = xml_fmt::format("<a><b><![CDATA[<x> & y]]></b><c>&lt;&amp;</c></a>", XmlIndent::Spaces(4)).unwrap();
    assert!(out.contains("<b><![CDATA[<x> & y]]></b>") && out.contains("<c>&lt;&amp;</c>"), "{out}");
    assert!(xml_fmt::format("<a><b></a>", XmlIndent::Tab).unwrap_err().contains("se esperaba </b>"));
    assert!(xml_fmt::format("<a>", XmlIndent::Tab).is_err());
    assert!(xml_fmt::format("<a/><b/>", XmlIndent::Tab).is_err());
    assert!(xml_fmt::format("<a x='1' x='2'/>", XmlIndent::Tab).is_err());
}

#[test]
fn xml_to_json_convention() {
    let xml = r#"<root id="7"><i k="a">1</i><i>2</i><empty/><t>x &amp; y</t><m>hola <b>b</b></m></root>"#;
    let js = xml2json::convert(xml, Indent::Minified).unwrap();
    assert_eq!(
        js,
        r##"{"root":{"@id":"7","i":[{"@k":"a","#text":"1"},"2"],"empty":null,"t":"x & y","m":{"b":"b","#text":"hola"}}}"##
    );
}

#[test]
fn base64_charsets_roundtrip() {
    let text = "ñandú — €";
    for (cs, v) in [(Charset::Utf8, Variant::Standard), (Charset::Utf16Le, Variant::UrlSafe), (Charset::Utf16Be, Variant::Standard)] {
        let enc = b64::encode(text, cs, v, true, None).unwrap();
        assert_eq!(b64::decode(&enc, cs, v).unwrap(), text, "{cs:?}");
    }
    assert_eq!(b64::encode("ñ", Charset::Latin1, Variant::Standard, true, None).unwrap(), "8Q==");
    assert_eq!(b64::decode("8Q", Charset::Latin1, Variant::Standard).unwrap(), "ñ"); // sin padding
    assert!(b64::encode("€", Charset::Latin1, Variant::Standard, true, None).is_err());
    assert!(b64::decode("8Q==", Charset::Utf8, Variant::Standard).unwrap_err().contains("otra codificación"));
    assert_eq!(b64::encode("hello", Charset::Utf8, Variant::Standard, true, None).unwrap(), "aGVsbG8=");
    assert_eq!(b64::encode("hello", Charset::Utf8, Variant::Standard, false, None).unwrap(), "aGVsbG8");
    assert_eq!(b64::decode("aGVs\nbG8=", Charset::Utf8, Variant::Standard).unwrap(), "hello");
}

#[test]
fn xslt_latin1_declared_output() {
    let xsl = r#"<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">
<xsl:output method="xml" encoding="ISO-8859-1" indent="yes"/>
<xsl:template match="/"><lista><xsl:for-each select="//item"><fila id="{@id}"><xsl:value-of select="."/></fila></xsl:for-each></lista></xsl:template></xsl:stylesheet>"#;
    let out = xslt::transform("<r><item id=\"1\">ñandú</item><item id=\"2\">á é</item></r>", xsl).unwrap();
    assert!(out.contains("ñandú") && out.contains("id=\"2\""), "{out}");
    assert_eq!(codec::declared_encoding(&out), Some(Charset::Latin1));
    let bytes = Charset::Latin1.encode(&out).unwrap();
    assert!(bytes.contains(&0xF1)); // ñ en ISO-8859-1
    let (back, cs, lossy) = codec::decode_file(&bytes, None);
    assert_eq!(cs, Charset::Latin1);
    assert!(!lossy && back == out);
    // XSLT -> XML a JSON encadenado
    let js = xml2json::convert(&out, Indent::Minified).unwrap();
    assert!(js.contains("ñandú"), "{js}");
}

#[test]
fn xslt_errors() {
    assert!(xslt::transform("<a/>", "no es xsl").is_err());
    assert!(xslt::transform("", "<x/>").is_err());
}

#[test]
fn codec_detect_and_declaration() {
    assert_eq!(codec::detect(b"\xEF\xBB\xBF<a/>"), Charset::Utf8);
    assert_eq!(codec::detect(b"\xFF\xFE<\0a\0"), Charset::Utf16Le);
    assert_eq!(codec::detect(b"<a>\xF1</a>"), Charset::Windows1252);
    assert_eq!(codec::detect(b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>x</a>"), Charset::Latin1);
    let s = codec::set_declared_encoding("<?xml version=\"1.0\" encoding=\"UTF-8\"?><a/>", Charset::Latin1);
    assert_eq!(s, "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a/>");
    let s = codec::set_declared_encoding("<?xml version='1.0'?><a/>", Charset::Utf16Le);
    assert_eq!(s, "<?xml version='1.0' encoding=\"UTF-16LE\"?><a/>");
}

#[test]
fn cli_commands() {
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(crate::cli::run(&a(&["json-format", "--indent", "min"]), "{ \"a\" : 1 }").unwrap(), "{\"a\":1}");
    assert_eq!(crate::cli::run(&a(&["b64-encode", "--charset", "iso-8859-1"]), "ñ").unwrap(), "8Q==");
    let st = r#"{"xml":"<a><b>1</b></a>","xsl":"<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" version=\"1.0\"><xsl:template match=\"/\"><o><xsl:value-of select=\"//b\"/></o></xsl:template></xsl:stylesheet>"}"#;
    let out = crate::cli::run(&a(&["xslt"]), st).unwrap();
    assert!(out.contains("<o>1</o>"), "{out}");
    assert!(crate::cli::run(&a(&["nope"]), "").is_err());
}
