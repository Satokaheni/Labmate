"""Wilson intervals and seeded bootstrap for the summary table."""

import pytest

from labbench.stats import bootstrap_median_diff, wilson


def test_wilson_known_values():
    assert wilson(20, 25) == pytest.approx((0.609, 0.911), abs=1e-3)


def test_bootstrap_is_seeded():
    assert bootstrap_median_diff([1, 2, 3], [2, 3, 4]) == bootstrap_median_diff(
        [1, 2, 3], [2, 3, 4]
    )


def test_bootstrap_point_estimate_is_median_difference():
    diff, lo, hi = bootstrap_median_diff([1, 2, 3], [2, 3, 4])
    assert diff == 1
    assert lo <= diff <= hi
