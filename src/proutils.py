"""ProUtils: puente entre los scripts Python y las funciones de la aplicación.

Uso en un script:
    import proutils as pu
    xml = pu.get_field("xsl_xml_in")
    salida = pu.xslt(xml, pu.get_field("xsl_xsl_in"))
    pu.set_field("xml2json_in", salida)
    pu.set_field("xml2json_out", pu.xml_to_json(salida))
    print("listo")

Los campos modificados con set_field se aplican en la aplicación solo si el
script termina sin errores. Todo el texto es str (Unicode).
"""
import atexit
import json
import os
import subprocess

__all__ = [
    "FIELDS", "ProUtilsError", "get_field", "set_field",
    "format_json", "format_xml", "xslt", "xml_to_json", "b64_encode", "b64_decode",
]

# Campos de la aplicación accesibles desde Python (entradas y salidas de cada módulo).
FIELDS = (
    "formater_json_in", "formater_json_out",
    "formater_xml_in", "formater_xml_out",
    "xsl_xml_in", "xsl_xsl_in", "xsl_out",
    "xml2json_in", "xml2json_out",
    "base64_in", "base64_out",
)

_CLI = os.environ["PROUTILS_CLI"]
with open(os.environ["PROUTILS_STATE"], encoding="utf-8") as _f:
    _state = json.load(_f)
_changes = {}


class ProUtilsError(Exception):
    """Error devuelto por una función de ProUtils."""


def _check(name):
    if name not in FIELDS:
        raise KeyError("Campo desconocido %r. Campos válidos: %s" % (name, ", ".join(FIELDS)))


def get_field(name):
    """Devuelve el texto actual de un campo (incluye lo cambiado con set_field)."""
    _check(name)
    return _changes.get(name, _state.get(name, ""))


def set_field(name, value):
    """Establece el texto de un campo; se aplica al terminar el script."""
    _check(name)
    _changes[name] = str(value)


def _run(args, text=""):
    p = subprocess.run([_CLI] + list(args), input=text.encode("utf-8"),
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if p.returncode != 0:
        raise ProUtilsError(p.stderr.decode("utf-8", "replace").strip())
    return p.stdout.decode("utf-8")


def _indent(indent):
    if indent is None or indent == 0 or indent == "min":
        return "min"
    return str(indent)  # número de espacios o "tab"


def format_json(text, indent=2):
    """Formatea JSON. indent: nº de espacios, "tab" o "min"/0 para minificar."""
    return _run(["json-format", "--indent", _indent(indent)], text)


def format_xml(text, indent=2):
    """Formatea XML. indent: nº de espacios, "tab" o "min"/0 para minificar."""
    return _run(["xml-format", "--indent", _indent(indent)], text)


def xslt(xml, xsl):
    """Aplica la hoja XSL al XML y devuelve el resultado."""
    return _run(["xslt"], json.dumps({"xml": xml, "xsl": xsl}))


def xml_to_json(xml, indent=2):
    """Convierte XML a JSON (atributos '@x', texto mixto '#text', repetidos en array)."""
    return _run(["xml2json", "--indent", _indent(indent)], xml)


def b64_encode(text, charset="utf-8", urlsafe=False, padding=True, wrap=0):
    """Codifica texto a Base64 usando la codificación de texto indicada."""
    args = ["b64-encode", "--charset", charset]
    if urlsafe:
        args.append("--urlsafe")
    if not padding:
        args.append("--no-pad")
    if wrap:
        args += ["--wrap", str(wrap)]
    return _run(args, text)


def b64_decode(text, charset="utf-8", urlsafe=False):
    """Decodifica Base64 a texto usando la codificación de texto indicada."""
    args = ["b64-decode", "--charset", charset]
    if urlsafe:
        args.append("--urlsafe")
    return _run(args, text)


@atexit.register
def _flush():
    path = os.environ.get("PROUTILS_OUT")
    if path and _changes:
        with open(path, "w", encoding="utf-8") as f:
            json.dump(_changes, f, ensure_ascii=False)
