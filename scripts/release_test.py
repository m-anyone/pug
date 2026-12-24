import io
import json
import subprocess
import unittest
from unittest.mock import patch

import release


def entry(tag, draft=False, prerelease=False):
    return {"tag_name": tag, "draft": draft, "prerelease": prerelease}


class ReleaseTests(unittest.TestCase):
    def check_history(self, target, pages, expected):
        with patch.dict("os.environ", GITHUB_REPOSITORY="test/pug", PUG_VERSION=target), \
                patch("subprocess.check_output", return_value=json.dumps(pages)) as gh, \
                patch("sys.stdout", new_callable=io.StringIO) as output:
            release.main()
        gh.assert_called_once_with([
            "gh", "api", "--paginate", "--slurp", "repos/test/pug/releases?per_page=100",
        ])
        self.assertEqual(output.getvalue(), f'upgrade_from="{",".join(expected)}"\n')

    def test_empty_history_and_failed_query_are_distinct(self):
        self.check_history("0.0.1", [[]], [])
        with patch("subprocess.check_output", side_effect=subprocess.CalledProcessError(1, "gh")):
            with self.assertRaises(subprocess.CalledProcessError):
                release.upgrade_from("test/pug", "0.0.1")

    def test_invalid_targets_stop_before_the_query(self):
        with patch("subprocess.check_output") as gh:
            for tag in ["01.2.3", "1.00.1", "v1.2.3", "1.2", "1.2.3-rc", f"1.2.{2**64}"]:
                with self.subTest(tag=tag), self.assertRaises(ValueError):
                    release.upgrade_from("test/pug", tag)
            gh.assert_not_called()

    def test_only_earlier_stable_numeric_tags_count_once(self):
        last = f"1.2.{2**64 - 1}"
        self.check_history("2.0.0", [
            [entry("1.9.0"), entry("2.0.0"), entry("3.0.0"), entry("1.11.0", draft=True)],
            [entry("1.10.0"), entry("1.9.0"), entry("1.12.0", prerelease=True), entry(last),
             entry("v1.2.3"), entry("1.2.3-rc"), entry("1.2.3+build"), entry("1.2.03"),
             entry("1.2.3\n"), entry(f"1.2.{2**64}"), entry("1.2." + "1" * 5000)],
        ], ["1.10.0", "1.9.0", last])

    def test_thirtieth_source_moves_out_when_another_version_is_published(self):
        previous = [f"0.9.{i * 2}" for i in range(30, 0, -1)]
        pages = [[entry(previous[-1])], [entry(tag) for tag in previous[:-1]]]
        self.check_history("1.0.0", pages, previous)
        self.check_history("2.0.0", pages + [[entry("1.0.0")]], ["1.0.0", *previous[:-1]])


if __name__ == "__main__":
    unittest.main()
