# Third-Party Notices

notes-rs is built on code adapted from the following upstream projects, each
MIT-licensed. Their original license texts are reproduced below as required.

## tnotes

- Source: https://github.com/0x1ocean/tnotes
- Commit: 0c403a84269eeb53e762a18f04e5c28c6e29d669
- License: MIT, Copyright (c) 2026 0x1ocean

notes-rs's `src/`, `vendor/edtui/`, and `tests/` originate from this project
and were adapted (renamed, rebranded, restructured) for notes-rs.

```
MIT License

Copyright (c) 2026 0x1ocean

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## edtui (vendored as edtui-tnotes)

- Source: https://github.com/preiter93/edtui (vendored fork under `vendor/edtui`)
- License: MIT, Copyright (c) 2023 Philipp Reiter
- Full text: `vendor/edtui/LICENSE.md`

## deez-notes (reference only, not incorporated)

- Source: https://github.com/BaLaurent/deez-notes
- Commit: bb98ffa0e356fba5317f9251f23edc2f0d4c9102
- License: MIT, Copyright (c) 2026 Laurent Baaziz

Inspected for comparison during Stage 1 foundation work. Its folder,
fuzzy-search, tagging, and CLI functionality is already covered by the
tnotes base, so no code was copied from it.
