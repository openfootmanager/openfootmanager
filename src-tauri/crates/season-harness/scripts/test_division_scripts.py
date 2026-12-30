"""What the scripts of #1524 must refuse, and how they rank a division's clubs.

  python3 -m unittest test_division_scripts     (from this folder)

Requires numpy and scipy.
"""

import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

import numpy as np

from division_favourites import comparable, tables_of
from division_seasons import read, report_seasons
from division_spread import pooled_sd, spread_rows

CLUBS = 12


def opening(seed, season=1):
    """The rows printed as a season is about to start, two clubs level at the top."""
    rows = [
        f"DIVISION_CLUB world=shipped seed={seed} season={season} nation=ENG tier=1 club=club-{club:02} "
        f"ovr={rating(club)} reputation=500 cash=1 wages=1 squad=22"
        for club in range(CLUBS)
    ]
    return [*rows, f"DIVISION_WORLD world=shipped seed={seed} season={season} s=0.02"]


def rating(club):
    return 70.5 if club < 2 else 70.5 - club


def table(seed, finishing_order):
    """The league season, in the order the clubs finished it."""
    return [
        f"DIVISION_SEASON world=shipped seed={seed} season=1 nation=ENG tier=1 club=club-{club:02} "
        f"ovr={rating(club)} points={60 - place} games=38 position={place}"
        for place, club in enumerate(finishing_order, start=1)
    ]


def full_run(seed, finishing_order=range(CLUBS)):
    done = f"DIVISION_DONE world=shipped seed={seed}"
    return [*opening(seed), *table(seed, finishing_order), *opening(seed, season=2), done]


class DivisionScripts(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def file(self, name, *runs):
        path = self.folder / name
        path.write_text("\n".join(line for run in runs for line in run) + "\n")
        return str(path)

    def test_the_finishing_order_does_not_pick_the_favourite(self):
        """Given two clubs level at the top, one the champion in one run and the other in another,
        when the tables are read, then the same club is the favourite in both."""
        backwards = [1, 0, *range(2, CLUBS)]
        won, _ = tables_of(self.file("won.txt", full_run(71)))
        lost, _ = tables_of(self.file("lost.txt", full_run(71, backwards)))

        key = ("shipped", 71, 1, "ENG", 1)
        self.assertEqual(won[key][0, 2], 1)
        self.assertEqual(lost[key][0, 2], 2)

    def test_the_season_report_takes_the_same_favourite(self):
        """Given level clubs of which the second by id is champion, when the seasons are reported,
        then the strongest club has not won the title."""
        path = self.file("lost.txt", full_run(71, [1, 0, *range(2, CLUBS)]))
        printed = StringIO()
        with redirect_stdout(printed):
            report_seasons("after", read(path)[1])

        self.assertIn("strongest club champion 0.0%", printed.getvalue())

    def test_a_missing_seed_is_refused(self):
        """Given two seeds before and one of them after, when they are compared, then it stops."""
        before = tables_of(self.file("before.txt", full_run(71), full_run(72)))
        after = tables_of(self.file("after.txt", full_run(71)))

        with self.assertRaisesRegex(SystemExit, "one side only.*72"):
            comparable(before, after)

    def test_sides_with_no_table_in_common_are_refused(self):
        """Given the same seasons measured, but no league table after, when they are compared, then it
        stops rather than report nothing."""
        before = tables_of(self.file("before.txt", full_run(71)))
        after = tables_of(self.file("after.txt", full_run(71, [])))

        with self.assertRaisesRegex(SystemExit, "no league table"):
            comparable(before, after)

    def test_a_table_missing_on_one_side_is_left_out(self):
        """Given one league table only one side finished, when they are compared, then the tables both
        have are kept."""
        before = tables_of(self.file("before.txt", full_run(71), full_run(72)))
        after = tables_of(self.file("after.txt", full_run(71), full_run(72, [])))

        with redirect_stdout(StringIO()):
            kept, _ = comparable(before, after)

        self.assertEqual(list(kept), [("shipped", 71, 1, "ENG", 1)])

    def test_an_opening_and_a_full_run_in_one_file_are_refused(self):
        """Given the opening-only rows of a seed followed by its full run, when either script reads
        them, then it stops: each club would count twice."""
        path = self.file("both.txt", opening(71), full_run(71))

        for reader in (read, spread_rows):
            with self.subTest(reader=reader.__name__):
                with self.assertRaisesRegex(SystemExit, "two runs are in one file"):
                    reader(path)

    def test_an_opening_cut_short_is_refused(self):
        """Given a log that stops halfway through a seed's last division, when its opening is read,
        then it stops: the clubs that are missing would change the spread."""
        path = self.file("cut.txt", opening(71), opening(72)[: CLUBS // 2])

        with self.assertRaisesRegex(SystemExit, "stop before their last club.*72"):
            spread_rows(path)

    def test_a_spread_is_the_root_of_the_tables_mean_variance(self):
        """Given tables of four and of two clubs with variances 13 and 1, when their spread is taken,
        then it is the root of 7, as in `src/divisions.rs`."""
        tables = [np.array([60.0, 64.0, 66.0, 70.0]), np.array([50.0, 52.0])]

        self.assertAlmostEqual(pooled_sd(tables), 7**0.5)


if __name__ == "__main__":
    unittest.main()
