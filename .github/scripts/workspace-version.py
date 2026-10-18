"""Print `[workspace.package] version` from the Cargo.toml text on stdin.

    python3 -I .github/scripts/workspace-version.py < Cargo.toml
    git show "$sha:Cargo.toml" | python3 -I .github/scripts/workspace-version.py

The release workflows compare and title builds by this value, so it is read
with a TOML parser rather than a line pattern. A pattern has to guess at what
the line looks like: `cargo xtask version` keeps a trailing `# comment` on it,
TOML allows any spacing around `=` and a '...' literal string, and other
tables have `version =` keys of their own.

Exits non-zero, printing nothing on stdout, when the text is not TOML or has
no such string. Needs Python 3.11 or newer for `tomllib`; `ubuntu-latest`
ships 3.12. `-I` keeps the interpreter from importing anything out of the
current directory or the environment.
"""

import sys
import tomllib

try:
    version = tomllib.load(sys.stdin.buffer)["workspace"]["package"]["version"]
except (ValueError, KeyError, TypeError) as err:
    # ValueError covers TOMLDecodeError and text that is not UTF-8; KeyError
    # and TypeError a missing table or a key that is not a table.
    sys.exit(f"workspace-version: no [workspace.package] version: {err!r}")

if not isinstance(version, str) or not version:
    sys.exit("workspace-version: [workspace.package] version is not a string")

print(version)
