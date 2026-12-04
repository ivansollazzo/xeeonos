#!/usr/bin/env python3
"""Write po/xeeonos-assistant.pot: the texts of tr("...") in src/*.rs.

xgettext reads Rust as C, which keeps the spaces after a `\\` at the end of
a line (Rust drops them); this reads Rust strings as Rust does.
Then: msgmerge --update po/it.po po/xeeonos-assistant.pot
"""
import glob
import os
import re

here = os.path.dirname(os.path.abspath(__file__))
texts, comments = [], {}
for path in sorted(glob.glob(os.path.join(here, "..", "src", "*.rs"))):
    src = open(path, encoding="utf-8").read()
    for m in re.finditer(r'(?<![A-Za-z_])tr\(\s*"', src):
        i, out = m.end(), []
        while src[i] != '"':
            c = src[i]
            if c == "\\":
                n = src[i + 1]
                if n == "\n":
                    i += 2
                    while src[i] in " \t\n":
                        i += 1
                    continue
                out.append({"n": "\n", "t": "\t", '"': '"', "\\": "\\", "'": "'"}[n])
                i += 2
                continue
            out.append(c)
            i += 1
        text = "".join(out)
        before = src[: m.start()].rstrip().splitlines()
        note = next((l.strip()[3:].strip() for l in reversed(before[-2:]) if "Translators:" in l), None)
        if text not in texts:
            texts.append(text)
        if note:
            comments[text] = note


def quote(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


with open(os.path.join(here, "xeeonos-assistant.pot"), "w", encoding="utf-8") as f:
    f.write('msgid ""\nmsgstr ""\n"Project-Id-Version: xeeonos-assistant\\n"\n'
            '"MIME-Version: 1.0\\n"\n"Content-Type: text/plain; charset=UTF-8\\n"\n'
            '"Content-Transfer-Encoding: 8bit\\n"\n\n')
    for t in texts:
        if t in comments:
            f.write(f"#. {comments[t]}\n")
        f.write(f"msgid {quote(t)}\nmsgstr \"\"\n\n")
print(f"{len(texts)} texts")
