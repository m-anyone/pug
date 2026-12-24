"""Generate one upgrade list for both executables and the GitHub release."""

import json
import os
import re
import subprocess

UPGRADE_LIMIT = 30
NUMBER = r"(?:0|[1-9][0-9]{0,19})"


def version(tag):
    # Match the updater's three canonical semver components, each a Rust u64.
    if not isinstance(tag, str) or not re.fullmatch(rf"{NUMBER}\.{NUMBER}\.{NUMBER}", tag):
        return None
    parts = tuple(map(int, tag.split(".")))
    return parts if max(parts) < 2**64 else None


def upgrade_from(repo, tag):
    target = version(tag)
    if target is None:
        raise ValueError("Invalid Pug release tag")
    pages = json.loads(subprocess.check_output([
        "gh", "api", "--paginate", "--slurp", f"repos/{repo}/releases?per_page=100",
    ]))
    # A backfilled release can be on any page. Rank all eligible versions together.
    previous = set()
    for page in pages:
        for release in page:
            if release["draft"] or release["prerelease"]:
                continue
            source = version(release["tag_name"])
            if source is not None and source < target:
                previous.add(source)
    recent = sorted(previous, reverse=True)[:UPGRADE_LIMIT]
    return ",".join(".".join(map(str, source)) for source in recent)


def main():
    sources = upgrade_from(os.environ["GITHUB_REPOSITORY"], os.environ["PUG_VERSION"])
    # fromJSON in the workflow distinguishes an empty first release from a lost output.
    print("upgrade_from=" + json.dumps(sources))


if __name__ == "__main__":
    main()
