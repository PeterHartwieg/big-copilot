import ast
import io
import json
import re
import sys
import tokenize

DIRECTIVE = re.compile(
    r"#\s*noqa(?::\s*[A-Z]+[0-9]+(?:\s*,\s*[A-Z]+[0-9]+)*)?\s*$"
    r"|#\s*type:\s*\S.*$"
    r"|#\s*pragma:\s*[a-z][a-z ]*$"
    r"|#\s*fmt:\s*(?:on|off|skip)\s*$"
    r"|#\s*ruff:\s*noqa\b.*$"
    r"|#\s*pyright:\s*\S.*$"
    r"|#\s*mypy:\s*\S.*$"
)
CODING = re.compile(r"^[ \t\f]*#.*?coding[:=][ \t]*[-\w.]+")


def units(text):
    starts = [0]
    for line in text.split("\n")[:-1]:
        starts.append(starts[-1] + len(line) + 1)
    lines = text.split("\n")

    wide = [0]
    if any(ord(c) > 0xFFFF for c in text):
        for c in text:
            wide.append(wide[-1] + (2 if ord(c) > 0xFFFF else 1))

    def offset(row, column):
        at = starts[row - 1] + column
        return wide[at] if len(wide) > 1 else at

    def byte_offset(row, byte_column):
        return offset(row, len(lines[row - 1].encode("utf-8")[:byte_column].decode("utf-8")))

    found = []
    uses_doc = False
    for token in tokenize.generate_tokens(io.StringIO(text).readline):
        if token.type == tokenize.NAME and token.string == "__doc__":
            uses_doc = True
        if token.type != tokenize.COMMENT:
            continue
        (row, column), (end_row, end_column) = token.start, token.end
        body = token.string
        directive = bool(
            (row == 1 and column == 0 and body.startswith("#!"))
            or (row <= 2 and CODING.match(lines[row - 1]))
            or DIRECTIVE.fullmatch(body)
        )
        found.append({"line": row, "endLine": end_row, "start": offset(row, column),
                      "end": offset(end_row, end_column), "kind": "comment", "directive": directive})
    tree = ast.parse(text)
    for node in ast.walk(tree):
        for field in ("body", "orelse", "finalbody"):
            body = getattr(node, field, None)
            for index, stmt in enumerate(body if isinstance(body, list) else []):
                if not (isinstance(stmt, ast.Expr) and isinstance(stmt.value, ast.Constant)
                        and isinstance(stmt.value.value, str)):
                    continue
                module_doc = isinstance(node, ast.Module) and field == "body" and index == 0
                found.append({"line": stmt.lineno, "endLine": stmt.end_lineno,
                              "start": byte_offset(stmt.lineno, stmt.col_offset),
                              "end": byte_offset(stmt.end_lineno, stmt.end_col_offset),
                              "kind": "docstring", "directive": module_doc and uses_doc})
    found.sort(key=lambda unit: unit["start"])
    return found


def main():
    files = json.loads(sys.stdin.buffer.read().decode("utf-8"))
    out = {}
    for path, text in files.items():
        try:
            out[path] = {"units": units(text)}
        except (SyntaxError, tokenize.TokenError, ValueError) as error:
            out[path] = {"error": str(error)}
    sys.stdout.buffer.write(json.dumps(out).encode("utf-8"))


if __name__ == "__main__":
    main()
