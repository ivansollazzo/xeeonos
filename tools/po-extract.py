#!/usr/bin/env python3
"""Write a .pot file: the texts to translate in Rust sources
(docs/translations.md).

    tools/po-extract.py <domain> <out.pot> <file.rs>...

Texts: the string literals in tr("..."), the constants in tr(NAME) (`const
NAME: &str = "...";` in the same file), and the steps of the installer
(progress.step("phase", "...") and progress.detail("..."), translated when
shown). A `// Translators:` comment on one of the two lines before goes
with the text. Rust strings are read as Rust does (xgettext reads them as
C and keeps the spaces after a `\\` at the end of a line).

Then, for each language: msgmerge --update <language>.po <out.pot>
"""
import re
import sys

ESCAPES = {"n": "\n", "t": "\t", '"': '"', "\\": "\\", "'": "'", "0": "\0"}


def literal(src, i):
    """The Rust string starting at src[i] == '"': (text, index after it)."""
    i, out = i + 1, []
    while src[i] != '"':
        c = src[i]
        if c == "\\":
            n = src[i + 1]
            if n == "\n":
                i += 2
                while src[i] in " \t\n":
                    i += 1
                continue
            if n == "u":
                end = src.index("}", i)
                out.append(chr(int(src[i + 3 : end], 16)))
                i = end + 1
                continue
            out.append(ESCAPES[n])
            i += 2
            continue
        out.append(c)
        i += 1
    return "".join(out), i + 1


def texts_of(path):
    src = open(path, encoding="utf-8").read()
    consts = {}
    for m in re.finditer(r'const ([A-Z_0-9]+): &str =\s*"', src):
        consts[m.group(1)] = literal(src, m.end() - 1)[0]
    found = []
    patterns = [
        r'(?<![A-Za-z_])tr(?:_word)?\(\s*"',
        r'progress\.step\(\s*"[a-z-]*",\s*"',
        r'progress\.detail\(\s*"',
    ]
    for pattern in patterns:
        for m in re.finditer(pattern, src):
            found.append((m.start(), literal(src, m.end() - 1)[0]))
    for m in re.finditer(r'(?<![A-Za-z_])tr\(\s*&?([A-Z_0-9]+)\s*\)', src):
        if m.group(1) in consts:
            found.append((m.start(), consts[m.group(1)]))
    out = []
    for start, text in sorted(found):
        before = src[:start].rstrip().splitlines()
        note = next(
            (l.strip()[3:].strip() for l in reversed(before[-2:]) if "Translators:" in l),
            None,
        )
        out.append((text, note))
    return out


def quote(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def main():
    domain, pot, files = sys.argv[1], sys.argv[2], sys.argv[3:]
    texts, notes = [], {}
    for path in files:
        for text, note in texts_of(path):
            if text not in texts:
                texts.append(text)
            if note:
                notes[text] = note
    with open(pot, "w", encoding="utf-8") as f:
        f.write(
            f'msgid ""\nmsgstr ""\n"Project-Id-Version: {domain}\\n"\n'
            '"MIME-Version: 1.0\\n"\n"Content-Type: text/plain; charset=UTF-8\\n"\n'
            '"Content-Transfer-Encoding: 8bit\\n"\n\n'
        )
        for t in texts:
            if t in notes:
                f.write(f"#. {notes[t]}\n")
            f.write(f"msgid {quote(t)}\nmsgstr \"\"\n\n")
    print(f"{pot}: {len(texts)} texts")


main()
